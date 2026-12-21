//! The ranking: every chunk of the scope scored by meaning (its vector)
//! and by words (BM25 of the chunk and of its file), demoted when it is a
//! test or short, the signals fused, the best kept.

use super::fuse::{Signals, Weights, fuse};
use super::identifier::Identifier;
use super::prior::{asks_for_tests, demotion, is_test, test_source};
use super::rank::{Hit, top};
use crate::lexical::{self, Bag, FileTerms, Merged, Term};
use crate::vectors::FileVectors;

/// One file of the scope with what each signal reads.
pub struct Indexed {
    pub path: String,
    pub vectors: FileVectors,
    pub terms: FileTerms,
}

/// The `n` best chunks of `files` for the question embedded as `question`
/// whose words are `words`. With only hashes the original spelling and
/// word order are unavailable. Search passes the raw query to rank_chunks.
pub fn hits(
    question: &[f32],
    words: &[Term],
    files: &[Indexed],
    weights: Weights,
    n: usize,
) -> Vec<Hit> {
    rank_chunks(question, words, files, weights, n, "")
}

pub(super) fn rank_chunks(
    question: &[f32],
    words: &[Term],
    files: &[Indexed],
    weights: Weights,
    n: usize,
    query: &str,
) -> Vec<Hit> {
    // A description can share incidental words with an entire file.
    // Keep keyword searches at full strength and let the embedding lead
    // on longer questions. Scale the supplied weights so cosine-only
    // evaluation still ignores every lexical and structural signal.
    let descriptive = query.split_whitespace().nth(5).is_some();
    let weights = if descriptive {
        Weights {
            chunk_words: weights.chunk_words * 0.25,
            file_words: weights.file_words * 0.25,
            ..weights
        }
    } else {
        weights
    };
    let short_weight = if descriptive { 0.5 } else { 1.0 };
    let test_weight = if descriptive { 2.0 } else { 1.0 } * super::TEST_DEMOTION;
    let prefer_tests = asks_for_tests(query);
    let identifier = Identifier::parse(query);
    let empty = Bag::default();
    let mut dense = Vec::new();
    let mut bags = Vec::new();
    let mut demotions = Vec::new();
    let mut owner = Vec::new();
    let mut spans = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let preferred = prefer_tests && test_source(&file.path);
        let test_file = is_test(&file.path);
        let rust_source = !test_file && file.path.ends_with(".rs");
        for (i, (span, score)) in file.vectors.scores(question).enumerate() {
            dense.push(score);
            bags.push(file.terms.bags().get(i).unwrap_or(&empty));
            let name_bonus = identifier.as_ref().map_or(0.0, |id| id.bonus(span));
            let inline = rust_source && span.name.starts_with("tests.");
            let test_cost = if preferred || (inline && prefer_tests) {
                -test_weight
            } else if test_file || inline {
                test_weight
            } else {
                0.0
            };
            demotions.push(short_weight * demotion(false, span) + test_cost - name_bonus);
            owner.push(index);
            spans.push((file.path.as_str(), span));
        }
    }
    let chunk_words = lexical::scores(words, &bags);
    let merged: Vec<Merged> = files.iter().map(|file| Merged(file.terms.bags())).collect();
    let per_file = lexical::scores(words, &merged);
    let file_words: Vec<f32> = owner.iter().map(|&index| per_file[index]).collect();
    let signals = Signals {
        dense: &dense,
        chunk_words: &chunk_words,
        file_words: &file_words,
        demotion: &demotions,
    };
    let mut fused = fuse(&signals, weights);
    if descriptive {
        break_close_tie(&mut fused, &chunk_words, weights.chunk_words * 2.0);
        let kinds = super::prior::declaration_kinds(query);
        if !kinds.is_empty() {
            // Slightly more than the short-declaration penalty, so a
            // close match can outrank a consumer of the declaration.
            for (score, (_, span)) in fused.iter_mut().zip(&spans) {
                if kinds.contains(&span.kind.as_str()) {
                    *score += 0.6 * weights.demotion;
                }
            }
        }
    }
    let scored = fused
        .into_iter()
        .zip(spans)
        .map(|(score, (path, span))| (score, path, span))
        .collect();
    top(scored, n)
}

/// For a close decision, favor a single clear lexical match in the chunk
/// itself. File vocabulary is shared by unrelated declarations. A relative
/// lead keeps the bonus small when several candidates say the same thing.
fn break_close_tie(scores: &mut [f32], words: &[f32], margin: f32) {
    if margin <= 0.0 || scores.len() < 2 {
        return;
    }
    let best = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut contenders = 0;
    let mut winner = 0;
    let mut first = 0.0;
    let mut second = 0.0_f32;
    for (i, (&score, &lexical)) in scores.iter().zip(words).enumerate() {
        if score < best - margin {
            continue;
        }
        contenders += 1;
        if lexical > first {
            second = first;
            first = lexical;
            winner = i;
        } else {
            second = second.max(lexical);
        }
    }
    if contenders >= 2 && first > 1.5 * second {
        scores[winner] += margin * (1.0 - second / first);
    }
}

#[cfg(test)]
mod tests {
    use super::break_close_tie;

    #[test]
    fn only_a_clear_local_word_match_breaks_a_close_decision() {
        let mut scores = [4.0, 3.9, 3.6];
        break_close_tie(&mut scores, &[2.0, 5.0, 100.0], 0.25);
        assert!(scores[1] > scores[0]);
        assert_eq!(scores[2], 3.6);
    }

    #[test]
    fn no_adjustment_without_a_distinct_winner_or_lexical_weight() {
        for (words, margin) in [
            ([0.0, 0.0], 0.25),
            ([4.0, 5.0], 0.25),
            ([1.0, 5.0], 0.0),
            ([5.0, 1.0], 0.05),
        ] {
            let mut scores = [4.0, 3.9];
            break_close_tie(&mut scores, &words, margin);
            assert_eq!(scores, [4.0, 3.9]);
        }
    }
}
