//! "Does this already exist?": for every function, method or class a
//! change adds or rewrites, the closest chunks elsewhere in the
//! repository by the cosine of their vectors. It ranks and shows; whether
//! a neighbour is a duplicate or only looks like one is the reviewer's
//! call, since a lookalike scores like a rewrite.

mod neighbours;
mod outside;
mod targets;

pub use crate::diff::{Hunks, Lines, parse as parse_diff};
pub use neighbours::{
    FLOOR, NEIGHBOURS, Neighbours, Probe, SHAPE_KINDS, SHORT_CHUNK_LINES, SHORT_FLOOR, floor_for,
    is_shape,
};
pub use targets::Changes;

use crate::cache::FileCache;
use crate::cache_dir::CacheDir;
use crate::chunk::{self, Chunk, Span};
use crate::embed::Embedder;
use crate::index::{Index, chunks_of};
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::render;
use crate::repo::{Repo, RepoSource, SingleRoot, shared_cache};
use crate::search::Hit;
use crate::vectors::DiskVectors;
use anyhow::{Context, Result};
use std::path::PathBuf;
use std::sync::Arc;
use targets::{Origin, Target};

/// A chunk of the change and its closest neighbours, best first.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub path: String,
    pub span: Span,
    pub neighbours: Vec<Hit>,
}

/// Every touched chunk, with or without neighbours, and how many source
/// files of the repository could not be compared (not embedded yet).
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub unindexed: usize,
}

pub struct Similar {
    source: Box<dyn RepoSource>,
    outlines: Outlines,
    index: Index,
}

impl Similar {
    /// `outlines` cuts the probed files; `index` holds the repository's
    /// vectors. Nothing is written: a probe is embedded, never cached.
    pub fn new(source: Box<dyn RepoSource>, outlines: Outlines, index: Index) -> Similar {
        Similar {
            source,
            outlines,
            index,
        }
    }

    pub fn standard(root: PathBuf, embedder: Arc<dyn Embedder>) -> Similar {
        let cache = CacheDir::of(&root);
        let outlines = || Outlines::new(Box::new(FileCache::new(&cache)), Outliners::code());
        let vectors = DiskVectors::new(&shared_cache(&root));
        let index = Index::new(outlines(), Arc::new(vectors), embedder);
        Similar::new(Box::new(SingleRoot::new(root.clone())), outlines(), index)
    }

    pub fn similar(&self, changes: &Changes) -> Result<String> {
        Ok(render::similar(&self.report(changes)?))
    }

    pub fn report(&self, changes: &Changes) -> Result<Report> {
        let repo = self.source.scan()?;
        let reads = |path: &str| self.index.reads(path);
        let targets = targets::collect(&repo, changes, &reads)?;
        let probes = self.probes(&repo, &targets)?;
        let probed: Vec<&str> = targets.iter().map(|t| t.path.as_str()).collect();
        let (neighbours, unindexed) = Neighbours::load(&repo, &self.index, &probed)?;
        let found = neighbours.closest(&probes);
        let findings = probes
            .into_iter()
            .zip(found)
            .map(|(probe, neighbours)| Finding {
                path: probe.path,
                span: probe.span,
                neighbours,
            })
            .collect();
        Ok(Report {
            findings,
            unindexed,
        })
    }

    /// The touched chunks of every target with their vectors: from the
    /// cache when the file's blob was embedded, otherwise embedded now in
    /// one call.
    fn probes(&self, repo: &Repo, targets: &[Target]) -> Result<Vec<Probe>> {
        let mut probes = Vec::new();
        let mut pending: Vec<(String, Chunk)> = Vec::new();
        for target in targets {
            if let Origin::Repo = target.origin
                && let Some(cached) = self.index.cached(repo, &target.path)?
            {
                let spans = cached.spans();
                for (i, span) in spans.iter().enumerate() {
                    if target.touches_own(span, spans) {
                        let vector = cached.vector(i).context("a cached vector is missing")?;
                        let (path, span) = (target.path.clone(), span.clone());
                        probes.push(Probe { path, span, vector });
                    }
                }
                continue;
            }
            let chunks = self.chunks(repo, target)?;
            let spans: Vec<Span> = chunks.iter().map(|chunk| chunk.span.clone()).collect();
            for (chunk, span) in chunks.into_iter().zip(&spans) {
                if target.touches_own(span, &spans) {
                    pending.push((target.path.clone(), chunk));
                }
            }
        }
        let texts: Vec<&str> = pending.iter().map(|(_, c)| c.text.as_str()).collect();
        if !texts.is_empty() {
            let vectors = self.index.embed_code(&texts)?;
            for ((path, chunk), vector) in pending.into_iter().zip(vectors) {
                let span = chunk.span;
                probes.push(Probe { path, span, vector });
            }
        }
        probes.sort_by(|a, b| (&a.path, a.span.start_line).cmp(&(&b.path, b.span.start_line)));
        Ok(probes)
    }

    fn chunks(&self, repo: &Repo, target: &Target) -> Result<Vec<Chunk>> {
        Ok(match &target.origin {
            Origin::Repo => chunks_of(&self.outlines, repo, &target.path)?.1,
            Origin::Outside(bytes) => {
                let outline = self.outlines.parse(&target.path, bytes);
                chunk::chunks(&target.path, &outline, &String::from_utf8_lossy(bytes))
            }
        })
    }
}
