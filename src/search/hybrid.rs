//! The ranking: every chunk of the scope scored by meaning (its vector)
//! and by words (BM25 of the chunk and of its file), demoted when it is a
//! test or short, the signals fused, the best kept.

use super::fuse::{Signals, Weights, fuse};
use super::prior::{demotion, is_test};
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
/// whose words are `words`.
pub fn hits(
    question: &[f32],
    words: &[Term],
    files: &[Indexed],
    weights: Weights,
    n: usize,
) -> Vec<Hit> {
    let empty = Bag::default();
    let mut dense = Vec::new();
    let mut bags = Vec::new();
    let mut demotions = Vec::new();
    let mut owner = Vec::new();
    let mut spans = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let test = is_test(&file.path);
        for (i, (span, score)) in file.vectors.scores(question).enumerate() {
            dense.push(score);
            bags.push(file.terms.bags().get(i).unwrap_or(&empty));
            demotions.push(demotion(test, span));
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
    let fused = fuse(&signals, weights);
    let scored = fused
        .into_iter()
        .zip(spans)
        .map(|(score, (path, span))| (score, path, span))
        .collect();
    top(scored, n)
}
