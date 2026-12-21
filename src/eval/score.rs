//! Whether a search found the answer, and how well a set of searches did:
//! first place, in the ten, mean reciprocal rank.

use super::question::{Answer, Question};
use crate::search::{Hit, TOP};
use serde::Serialize;

/// The place (1 first) of the first hit that is an answer of `question`,
/// within the first `TOP`; `None` when none of them is. A hit is an answer
/// when it is in the answer's file and its lines cover the answer's line,
/// however the hit names its chunk (`Type.method`, `impl Type`, a header).
pub fn rank(hits: &[Hit], question: &Question) -> Option<usize> {
    hits.iter()
        .take(TOP)
        .position(|hit| question.answers().any(|answer| covers(hit, answer)))
        .map(|index| index + 1)
}

pub(super) fn covers(hit: &Hit, answer: &Answer) -> bool {
    hit.path == answer.file && (hit.span.start_line..=hit.span.end_line).contains(&answer.line)
}

/// The places of a group of questions, added up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tally {
    questions: usize,
    first: usize,
    in_ten: usize,
    reciprocal: f64,
}

impl Tally {
    pub fn add(&mut self, rank: Option<usize>) {
        self.questions += 1;
        if let Some(rank) = rank {
            self.first += usize::from(rank == 1);
            self.in_ten += 1;
            self.reciprocal += 1.0 / rank as f64;
        }
    }

    pub fn questions(&self) -> usize {
        self.questions
    }

    /// As shares of the questions; all zero for none.
    pub fn metrics(&self) -> Metrics {
        let share = |count: f64| match self.questions {
            0 => 0.0,
            n => count / n as f64,
        };
        Metrics {
            first: share(self.first as f64),
            in_ten: share(self.in_ten as f64),
            mrr: share(self.reciprocal),
        }
    }
}

/// A group's result: the share answered first, the share answered within
/// the ten, and the mean of 1/place (0 for an answer not in the ten).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Metrics {
    pub first: f64,
    pub in_ten: f64,
    pub mrr: f64,
}
