//! The embedded chunks of one file, kept by its blob id and the vector
//! space (embedder and chunker) they were made in.

mod codec;
mod disk;

pub use disk::{DiskVectors, VECTORS_FOLDER};

use crate::chunk::Span;
use half::f16;
use std::collections::HashMap;
use std::sync::Mutex;

/// Every chunk of one file with its vector, in f16: half the bytes of f32
/// and far more precision than a cosine ranking needs.
#[derive(Debug, Clone, PartialEq)]
pub struct FileVectors {
    dims: usize,
    spans: Vec<Span>,
    values: Vec<f16>,
}

impl FileVectors {
    /// `vectors[i]` belongs to `spans[i]`; `None` when a count or a length
    /// does not match.
    pub fn new(dims: usize, spans: Vec<Span>, vectors: &[Vec<f32>]) -> Option<FileVectors> {
        if dims == 0 || spans.len() != vectors.len() || vectors.iter().any(|v| v.len() != dims) {
            return None;
        }
        let values = vectors
            .iter()
            .flatten()
            .map(|&x| f16::from_f32(x))
            .collect();
        Some(FileVectors {
            dims,
            spans,
            values,
        })
    }

    pub(crate) fn from_parts(dims: usize, spans: Vec<Span>, values: Vec<f16>) -> Option<Self> {
        let fits = spans.len().checked_mul(dims) == Some(values.len());
        (dims > 0 && fits).then_some(FileVectors {
            dims,
            spans,
            values,
        })
    }

    pub fn dims(&self) -> usize {
        self.dims
    }

    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// The vector of `spans()[i]`, widened to f32.
    pub fn vector(&self, i: usize) -> Option<Vec<f32>> {
        let start = i.checked_mul(self.dims)?;
        let row = self.values.get(start..start + self.dims)?;
        Some(row.iter().map(|x| x.to_f32()).collect())
    }

    pub(crate) fn values(&self) -> &[f16] {
        &self.values
    }

    /// Each span with the dot product of its vector and `query`.
    pub fn scores<'a>(&'a self, query: &'a [f32]) -> impl Iterator<Item = (&'a Span, f32)> + 'a {
        self.spans
            .iter()
            .zip(self.values.chunks_exact(self.dims))
            .map(move |(span, vector)| {
                let dot = vector.iter().zip(query).map(|(v, q)| v.to_f32() * q).sum();
                (span, dot)
            })
    }
}

pub trait VectorCache: Send + Sync {
    /// Optional hint for a changed path, with hashes in the old vector order.
    fn previous(&self, _space: &str, _path: &str) -> Option<(FileVectors, Vec<String>)> {
        None
    }
    fn remember(&self, _space: &str, _path: &str, _sha: &str, _hashes: &[String]) {}

    /// The vectors of the blob `sha` in `space`; a corrupt entry is a miss.
    fn get(&self, space: &str, sha: &str) -> Option<FileVectors>;
    /// Best effort: a cache that cannot be written only costs an embedding.
    fn put(&self, space: &str, sha: &str, vectors: &FileVectors);
}

/// For tests and for a run that must leave nothing on disk.
#[derive(Default)]
pub struct MemoryVectors {
    entries: Mutex<HashMap<(String, String), FileVectors>>,
}

impl VectorCache for MemoryVectors {
    fn get(&self, space: &str, sha: &str) -> Option<FileVectors> {
        let key = (space.to_owned(), sha.to_owned());
        self.entries.lock().ok()?.get(&key).cloned()
    }

    fn put(&self, space: &str, sha: &str, vectors: &FileVectors) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert((space.to_owned(), sha.to_owned()), vectors.clone());
        }
    }
}
