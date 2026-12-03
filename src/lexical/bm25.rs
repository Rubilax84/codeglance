//! Okapi BM25 over whatever counts words: a chunk, or a whole file as the
//! sum of its chunks. Standard settings, no tuning to one repository.

use super::terms::{Bag, Term};

const K1: f32 = 1.2;
const B: f32 = 0.75;

/// Something BM25 can score: its length in words and the count of a term.
pub trait Document {
    fn words(&self) -> u32;
    fn count(&self, term: Term) -> u32;
}

impl Document for Bag {
    fn words(&self) -> u32 {
        self.len()
    }
    fn count(&self, term: Term) -> u32 {
        Bag::count(self, term)
    }
}

impl<D: Document> Document for &D {
    fn words(&self) -> u32 {
        (*self).words()
    }
    fn count(&self, term: Term) -> u32 {
        (*self).count(term)
    }
}

/// A file as one document: the sum of its chunks' bags.
pub struct Merged<'a>(pub &'a [Bag]);

impl Document for Merged<'_> {
    fn words(&self) -> u32 {
        self.0.iter().map(Bag::len).fold(0, u32::saturating_add)
    }
    fn count(&self, term: Term) -> u32 {
        self.0.iter().map(|bag| bag.count(term)).sum()
    }
}

/// One score per document, in order; 0 for a document without any of
/// `query`'s terms, and for every document when `query` is empty. How rare
/// a term is is counted over `docs` alone, so a target scores its scope.
pub fn scores<D: Document>(query: &[Term], docs: &[D]) -> Vec<f32> {
    if query.is_empty() || docs.is_empty() {
        return vec![0.0; docs.len()];
    }
    let counts: Vec<u32> = docs
        .iter()
        .flat_map(|doc| query.iter().map(move |&term| doc.count(term)))
        .collect();
    let n = docs.len() as f32;
    let idf: Vec<f32> = (0..query.len())
        .map(|q| {
            let df = counts
                .iter()
                .skip(q)
                .step_by(query.len())
                .filter(|&&c| c > 0);
            let df = df.count() as f32;
            (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
        })
        .collect();
    let lengths: Vec<f32> = docs.iter().map(|doc| doc.words() as f32).collect();
    let average = (lengths.iter().sum::<f32>() / n).max(1.0);
    lengths
        .iter()
        .zip(counts.chunks_exact(query.len()))
        .map(|(&length, counts)| {
            let norm = K1 * (1.0 - B + B * length / average);
            counts
                .iter()
                .zip(&idf)
                .filter(|&(&count, _)| count > 0)
                .map(|(&count, idf)| {
                    let tf = count as f32;
                    idf * tf * (K1 + 1.0) / (tf + norm)
                })
                .sum()
        })
        .collect()
}
