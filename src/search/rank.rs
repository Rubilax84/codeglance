//! The best chunks by a score already computed.

use crate::chunk::Span;
use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: String,
    pub span: Span,
    pub score: f32,
}

/// The `n` highest of `scored`, best first; a tie goes by path, then line,
/// so the answer is the same every time.
pub fn top(mut scored: Vec<(f32, &str, &Span)>, n: usize) -> Vec<Hit> {
    let order = |a: &(f32, &str, &Span), b: &(f32, &str, &Span)| -> Ordering {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.cmp(b.1))
            .then_with(|| a.2.start_line.cmp(&b.2.start_line))
    };
    if scored.len() > n && n > 0 {
        scored.select_nth_unstable_by(n - 1, order);
    }
    scored.truncate(n);
    scored.sort_by(order);
    scored
        .into_iter()
        .map(|(score, path, span)| Hit {
            path: path.to_owned(),
            span: span.clone(),
            score,
        })
        .collect()
}
