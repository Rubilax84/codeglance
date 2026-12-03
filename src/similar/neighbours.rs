//! Every cached chunk of the repository, loaded once per run, and the
//! closest of them to a chunk by cosine.

use crate::chunk::Span;
use crate::index::Index;
use crate::repo::Repo;
use crate::search::{Hit, is_test, top};
use crate::vectors::FileVectors;
use anyhow::Result;
use std::collections::HashSet;

/// How many neighbours a chunk lists.
pub const NEIGHBOURS: usize = 3;
/// Measured on a TypeScript monorepo with CodeRankEmbed (28k chunks): two
/// chunks of different files picked at random pass this 1.7% of the time
/// (median 0.11, 99th percentile 0.38), while every one of 24 rewrites of
/// an existing function scored 0.38 to 0.78 with its original. Higher
/// would start losing rewrites, and recall is the point.
pub const FLOOR: f32 = 0.35;
/// A chunk of fewer lines than this (a one-line constant) resembles
/// dozens of others by shape alone ...
pub const SHORT_CHUNK_LINES: usize = 3;
/// ... so it lists only a near-copy, such as a constant defined twice.
pub const SHORT_FLOOR: f32 = 0.9;

/// Kinds that declare a shape, not behaviour. Two of them with like
/// fields score like a rewrite (on one 59-file diff they were a sixth of
/// the pairs, none a duplicate), so they list only a near-copy, and only
/// of another shape: an interface is never a second implementation of a
/// function. `const` is not here, since an arrow function is one.
pub const SHAPE_KINDS: [&str; 3] = ["interface", "type", "enum"];

pub fn is_shape(span: &Span) -> bool {
    SHAPE_KINDS.contains(&span.kind.as_str())
}

/// The lowest cosine a neighbour of a chunk on `span` may have.
pub fn floor_for(span: &Span) -> f32 {
    let lines = span.end_line.saturating_sub(span.start_line) + 1;
    if lines < SHORT_CHUNK_LINES || is_shape(span) {
        SHORT_FLOOR
    } else {
        FLOOR
    }
}

/// A chunk to find neighbours for: where it is and its vector.
pub struct Probe {
    pub path: String,
    pub span: Span,
    pub vector: Vec<f32>,
}

/// The chunks a probe may be compared with.
pub struct Neighbours {
    files: Vec<(String, FileVectors)>,
}

impl Neighbours {
    pub fn new(files: Vec<(String, FileVectors)>) -> Neighbours {
        Neighbours { files }
    }

    /// Every embedded source file of `repo`, each read once, tests and
    /// test data left out (a test repeats the code it exercises); and how
    /// many others are not embedded yet, `probed` files not counted.
    pub fn load(repo: &Repo, index: &Index, probed: &[&str]) -> Result<(Neighbours, usize)> {
        let mut files = Vec::new();
        let mut unindexed = 0;
        for (path, _) in repo.files() {
            if !index.reads(path) || is_test(path) {
                continue;
            }
            match index.cached(repo, path)? {
                Some(vectors) => files.push((path.to_owned(), vectors)),
                None if probed.contains(&path) => {}
                None => unindexed += 1,
            }
        }
        Ok((Neighbours::new(files), unindexed))
    }

    /// For each probe, the `NEIGHBOURS` closest chunks of other files with
    /// a cosine of at least its `floor_for`, one per file, best first, a
    /// shape only beside a shape and behaviour beside behaviour. Each
    /// stored vector is widened once and compared with every probe.
    pub fn closest(&self, probes: &[Probe]) -> Vec<Vec<Hit>> {
        let floors: Vec<f32> = probes.iter().map(|probe| floor_for(&probe.span)).collect();
        let shapes: Vec<bool> = probes.iter().map(|probe| is_shape(&probe.span)).collect();
        let mut passed: Vec<Vec<(f32, &str, &Span)>> = vec![Vec::new(); probes.len()];
        let mut wide = Vec::new();
        for (path, vectors) in &self.files {
            let rows = vectors.values().chunks_exact(vectors.dims());
            for (span, row) in vectors.spans().iter().zip(rows) {
                wide.clear();
                wide.extend(row.iter().map(|x| x.to_f32()));
                let shape = is_shape(span);
                let paired = probes
                    .iter()
                    .zip(passed.iter_mut())
                    .zip(floors.iter().zip(&shapes));
                for ((probe, kept), (&floor, &probe_shape)) in paired {
                    if probe.path == *path || probe_shape != shape {
                        continue;
                    }
                    let cosine = dot(&probe.vector, &wide);
                    if cosine >= floor {
                        kept.push((cosine, path.as_str(), span));
                    }
                }
            }
        }
        passed
            .into_iter()
            .map(|kept| top(best_per_file(kept), NEIGHBOURS))
            .collect()
    }
}

/// The closest chunk of each file only: three methods of one class that
/// all resemble the probe would hide the other file that holds its twin.
fn best_per_file<'a>(mut kept: Vec<(f32, &'a str, &'a Span)>) -> Vec<(f32, &'a str, &'a Span)> {
    kept.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = HashSet::new();
    kept.retain(|(_, path, _)| seen.insert(*path));
    kept
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
