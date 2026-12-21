//! Offline experiment only. Rank before looking at labels, then measure
//! both orders against the same file/line answers as ordinary evaluation.

use super::{Set, question::Question, score, visit};
use crate::embed::Embedder;
use crate::lexical::{self, Bag};
use crate::render::search_hits;
use crate::repo::{Repo, Root};
use crate::search::{Hit, Search, TOP, WEIGHTS};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

const DEPTH: usize = 20;
const HEADER_BONUS: f32 = 0.5;

/// One JSON record per question. Only checked, fully indexed corpora enter
/// the experiment. The normal search path never reads candidate bodies.
pub fn run(
    set: &Set,
    corpora: &Path,
    open: &dyn Fn(&Root) -> Result<Search>,
    said: &mut dyn FnMut(String),
    k: u8,
) -> Result<Vec<Value>> {
    compare(set, corpora, open, said, k, None)
}

/// With a model, use its query/code encoder pair for the header experiment.
pub fn compare(
    set: &Set,
    corpora: &Path,
    open: &dyn Fn(&Root) -> Result<Search>,
    said: &mut dyn FnMut(String),
    k: u8,
    model: Option<&dyn Embedder>,
) -> Result<Vec<Value>> {
    let k = usize::from(k);
    ensure!(
        (TOP..=DEPTH).contains(&k),
        "audit depth must be {TOP}..={DEPTH}"
    );
    let mut rows = Vec::new();
    visit(set, corpora, open, said, |root, search, questions| {
        let repo = root.source().scan()?;
        for question in questions {
            rows.push(measure(search, &repo, question, k, model)?);
        }
        Ok(())
    })?;
    Ok(rows)
}

fn measure(
    search: &Search,
    repo: &Repo,
    q: &Question,
    k: usize,
    model: Option<&dyn Embedder>,
) -> Result<Value> {
    let start = Instant::now();
    let ranked = search.rank(repo, &q.q, None, WEIGHTS, false, DEPTH)?;
    let search_us = start.elapsed().as_micros();
    ensure!(
        ranked.unindexed == 0,
        "incomplete index during candidate audit"
    );
    let hits = ranked.hits;
    let start = Instant::now();
    let reordered = rerank(repo, &q.q, &hits[..k.min(hits.len())], model)?;
    let rerank_us = start.elapsed().as_micros();

    let matches = |hit: &Hit| q.answers().any(|a| score::covers(hit, a));
    let candidates: Vec<_> = hits
        .iter()
        .map(|hit| {
            json!({
                "file": hit.path, "span": hit.span, "score": hit.score, "covers": matches(hit)
            })
        })
        .collect();
    let display = |items: &[Hit]| search_hits(&items[..TOP.min(items.len())], 0);
    Ok(json!({
        "semantic": model.is_some(), "corpus": q.corpus, "split": q.split, "query": q.q, "k": k,
        "rank20": hits.iter().position(matches).map(|i| i + 1),
        "before": score::rank(&hits, q), "after": score::rank(&reordered, q),
        "multiple_labels": !q.also.is_empty(),
        "candidates": candidates, "search_us": search_us, "rerank_us": rerank_us,
        "baseline_text": display(&hits), "reranked_text": display(&reordered)
    }))
}

fn rerank(
    repo: &Repo,
    query: &str,
    hits: &[Hit],
    model: Option<&dyn Embedder>,
) -> Result<Vec<Hit>> {
    let mut files = HashMap::new();
    let mut headers = Vec::with_capacity(hits.len());
    for hit in hits {
        if !files.contains_key(&hit.path) {
            let bytes = repo.read(&hit.path)?;
            files.insert(&hit.path, String::from_utf8_lossy(&bytes).into_owned());
        }
        let span = &hit.span;
        let lines = files[&hit.path]
            .lines()
            .skip(span.start_line.saturating_sub(1))
            .take(span.end_line.saturating_sub(span.start_line) + 1);
        headers.push(header(lines));
    }
    let scores = if let Some(model) = model {
        semantic_scores(model, query, &headers)?
    } else {
        let bags: Vec<_> = headers.iter().map(|text| Bag::of_text(text)).collect();
        lexical::scores(&lexical::query_terms(query), &bags)
    };
    let best = scores.iter().copied().fold(0.0, f32::max);
    let mut result = hits.to_vec();
    if best > 0.0 {
        for (hit, score) in result.iter_mut().zip(scores) {
            hit.score += HEADER_BONUS * score / best;
        }
        result.sort_by(|a, b| b.score.total_cmp(&a.score));
    }
    Ok(result)
}

// Subtract the lowest cosine before scaling to the same [0, 0.5] bonus
// as the lexical arm. Identical vectors then leave the original order intact.
fn semantic_scores(model: &dyn Embedder, query: &str, headers: &[String]) -> Result<Vec<f32>> {
    if headers.is_empty() {
        return Ok(Vec::new());
    }
    let question = model.embed_query(query)?;
    let texts: Vec<_> = headers.iter().map(String::as_str).collect();
    let vectors = model.embed_code(&texts)?;
    ensure!(
        vectors.len() == headers.len(),
        "wrong number of header vectors"
    );
    let mut scores = Vec::with_capacity(headers.len());
    for vector in vectors {
        ensure!(
            vector.len() == question.len() && vector.len() == model.dims(),
            "wrong header vector dimensions"
        );
        let score: f32 = vector.iter().zip(&question).map(|(x, y)| x * y).sum();
        ensure!(score.is_finite(), "invalid header cosine");
        scores.push(score);
    }
    let floor = scores.iter().copied().fold(f32::INFINITY, f32::min);
    for score in &mut scores {
        *score -= floor;
    }
    Ok(scores)
}

// A bounded approximation of a signature. Stop at the declaration line,
// excluding any same-line body after the opening brace.
fn header<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let mut text = String::new();
    let mut block = false;
    for line in lines.take(24) {
        let line = line.trim();
        let comment =
            block || line.starts_with("/*") || line.starts_with("//") || line.starts_with('#');
        block = (block || line.starts_with("/*")) && !line.contains("*/");
        let declaration = !comment && !line.is_empty() && !line.starts_with('@');
        let part = if declaration {
            line.split('{').next().unwrap_or_default()
        } else {
            line
        };
        text.extend(part.chars().take(512));
        if declaration {
            break;
        }
        text.push(' ');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::header;

    #[test]
    fn comments_and_declaration_without_body() {
        let text = header("/* create\n order */\n#[inline]\nfn save() { noise() }\nmore".lines());
        assert!(text.contains("create order"));
        assert!(text.contains("fn save()"));
        assert!(!text.contains("noise"));
        assert!(!text.contains("more"));
    }
}
