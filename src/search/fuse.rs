//! One score per chunk from the separate signals. The question's vector
//! ranks by meaning, BM25 by the words it shares with a chunk and with the
//! chunk's whole file; each is brought to a common scale first, because a
//! cosine and a BM25 score mean nothing side by side.

/// What is known about every chunk of the scope, in one order.
pub struct Signals<'a> {
    /// The cosine of each chunk with the question.
    pub dense: &'a [f32],
    /// BM25 of each chunk.
    pub chunk_words: &'a [f32],
    /// BM25 of each chunk's whole file.
    pub file_words: &'a [f32],
    /// What the chunk loses before any question (see `prior`).
    pub demotion: &'a [f32],
}

/// How much each signal counts, in standard deviations of the cosine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weights {
    pub chunk_words: f32,
    pub file_words: f32,
    /// How much of a chunk's demotion it loses: 1 in the formula, 0 for
    /// the cosine alone.
    pub demotion: f32,
}

/// The file's words count most (a question names what a file is about
/// more often than what one function does), but every chunk of the file
/// that matches the words best gains the whole weight: at 2 that file's
/// chunks, related or not, filled the top ten over an answer the cosine
/// put first by up to two standard deviations, often in a file of many small
/// helpers that shares none of the question's words. Halved, with the
/// chunk's words in the same 1:2 ratio, the words still decide among
/// chunks of about the same meaning. Chosen on the `tune` half of the
/// evaluation set (eval/README.md, #12): MRR 0.50 to 0.55 there, 0.53 to
/// 0.59 on `held` (the cosine alone 0.56), and 0.72 to 0.74 on questions
/// that name the code.
pub const WEIGHTS: Weights = Weights {
    chunk_words: 0.5,
    file_words: 1.0,
    demotion: 1.0,
};

/// The model alone: the chunks in the order of their cosine with the
/// question, no words and no demotion; what `codeglance eval` holds the
/// whole formula against.
pub const COSINE_ALONE: Weights = Weights {
    chunk_words: 0.0,
    file_words: 0.0,
    demotion: 0.0,
};

/// The cosine as standard scores over the scope (how unusually close a
/// chunk is), plus each BM25 as a share of its best: the chunk that best
/// matches the words gains the whole weight, one without them nothing.
pub fn fuse(signals: &Signals, weights: Weights) -> Vec<f32> {
    let dense = standard(signals.dense);
    let chunk = share_of_best(signals.chunk_words);
    let file = share_of_best(signals.file_words);
    (0..dense.len())
        .map(|i| {
            dense[i] + weights.chunk_words * chunk[i] + weights.file_words * file[i]
                - weights.demotion * signals.demotion[i]
        })
        .collect()
}

/// `(x - mean) / deviation`; all zero when every value is the same.
fn standard(values: &[f32]) -> Vec<f32> {
    let n = values.len().max(1) as f32;
    let mean = values.iter().sum::<f32>() / n;
    let deviation = (values.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt();
    match deviation > 0.0 {
        true => values.iter().map(|x| (x - mean) / deviation).collect(),
        false => vec![0.0; values.len()],
    }
}

/// Each value over the largest; all zero when nothing scored.
fn share_of_best(values: &[f32]) -> Vec<f32> {
    let best = values.iter().copied().fold(0.0, f32::max);
    match best > 0.0 {
        true => values.iter().map(|x| x / best).collect(),
        false => vec![0.0; values.len()],
    }
}
