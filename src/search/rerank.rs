//! Rerank close results by the requested operation. A function that checks
//! an error and one that raises it can share almost all their vocabulary.
use super::{Hit, Indexed};
use crate::lexical::parts;
use anyhow::{Result, ensure};

const MARGIN: f32 = 0.6;

struct Intent {
    description: &'static str,
    names: &'static [&'static str],
}

fn intent(query: &str) -> Option<Intent> {
    let mut tokens = query.split_whitespace();
    let first = tokens.next()?.to_ascii_lowercase();
    let (description, names): (&str, &[&str]) = match first.as_str() {
        "raise" | "throw" => (
            "raise an exception or throw an error",
            &["throw", "raise", "panic", "fail"],
        ),
        "convert" | "transform" | "turn" if tokens.any(|w| matches!(w, "to" | "into")) => (
            "convert a value from one type to another",
            &["convert", "to", "into", "from", "cast"],
        ),
        "parse" | "decode" => (
            "parse or decode an input value",
            &["parse", "decode", "deserialize"],
        ),
        "encode" | "serialize" | "serialise" => (
            "encode or serialize an output value",
            &["serialize", "serialise", "encode", "marshal"],
        ),
        "remove" | "delete" => (
            "delete or remove an item",
            &["delete", "remove", "erase", "drop"],
        ),
        "load" | "read" => ("load or read stored data", &["load", "read", "fetch"]),
        "save" | "store" | "persist" => (
            "write and persist data",
            &["write", "save", "store", "persist"],
        ),
        "fake" | "mock" | "stub" => ("mock implementation for testing", &["fake", "mock", "stub"]),
        _ => return None,
    };
    Some(Intent { description, names })
}

pub(super) fn refine(
    encode: impl FnOnce(&str) -> Result<Vec<f32>>,
    query: &str,
    files: &[Indexed],
    hits: &mut [Hit],
) -> Result<()> {
    let Some(intent) = intent(query) else {
        return Ok(());
    };
    let Some(first) = hits.first() else {
        return Ok(());
    };
    let n = hits
        .iter()
        .take(super::TOP)
        .take_while(|h| first.score - h.score < MARGIN)
        .count();
    if n < 2 {
        return Ok(());
    }
    let supported: Vec<_> = hits[..n]
        .iter()
        .map(|h| {
            let name = h.span.name.rsplit('.').next().unwrap_or_default();
            name.split(|c: char| !c.is_alphanumeric())
                .flat_map(parts)
                .any(|word| {
                    intent
                        .names
                        .iter()
                        .any(|term| word.eq_ignore_ascii_case(term))
                })
        })
        .collect();
    if supported[0] || !supported.iter().any(|x| *x) {
        return Ok(());
    }
    let v = encode(intent.description)?;
    let mut scores = Vec::new();
    for hit in &hits[..n] {
        let Some(file) = files.iter().find(|f| f.path == hit.path) else {
            return Ok(());
        };
        ensure!(v.len() == file.vectors.dims(), "wrong query vector size");
        let Some(row) = file
            .vectors
            .spans()
            .iter()
            .position(|s| *s == hit.span)
            .and_then(|i| file.vectors.vector(i))
        else {
            return Ok(());
        };
        let cos: f32 = row.iter().zip(&v).map(|(x, y)| x * y).sum();
        ensure!(cos.is_finite(), "invalid cosine");
        scores.push(cos);
    }
    for i in 1..n {
        if supported[i] {
            hits[i].score += ((scores[i] - scores[0]) * 6.0).clamp(0.0, MARGIN);
        }
    }
    hits[..n].sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Span;
    use crate::vectors::FileVectors;

    fn candidates() -> ([Indexed; 1], Vec<Hit>) {
        let path = "orders.ts".to_owned();
        let hits: Vec<_> = ["isInvalid", "raiseError", "panic"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| Hit {
                path: path.clone(),
                span: Span {
                    name: name.into(),
                    kind: "function".into(),
                    start_line: i + 1,
                    end_line: i + 1,
                },
                score: [3.0, 2.8, 2.0][i],
            })
            .collect();
        let spans = hits.iter().map(|hit| hit.span.clone()).collect();
        let vectors =
            FileVectors::new(2, spans, &[vec![1., 0.], vec![0., 1.], vec![0., 1.]]).unwrap();
        (
            [Indexed {
                path,
                vectors,
                terms: Default::default(),
            }],
            hits,
        )
    }

    #[test]
    fn an_operation_needs_both_a_name_match_and_better_semantics() {
        let (files, mut hits) = candidates();
        let before = hits.clone();
        let query = "throw an exception for invalid orders";
        refine(|_| Ok(vec![1., 0.]), query, &files, &mut hits).unwrap();
        assert_eq!(hits, before);
        assert!(refine(|_| Ok(vec![f32::NAN, 0.]), query, &files, &mut hits).is_err());
        assert_eq!(hits, before);
        refine(|_| Ok(vec![0., 1.]), query, &files, &mut hits).unwrap();
        assert_eq!(hits[0].span.name, "raiseError");
        assert_eq!(hits[2], before[2]);
        refine(
            |_| panic!("leader already matches"),
            query,
            &files,
            &mut hits,
        )
        .unwrap();
        refine(
            |_| panic!("no matching operation"),
            "read recent orders from a file",
            &files,
            &mut hits,
        )
        .unwrap();
    }
}
