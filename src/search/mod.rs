//! "Where is the code that does X": the question embedded and split into
//! words, compared with every chunk of the scope by brute force (no
//! approximate index: tens of thousands of chunks take milliseconds), the
//! best chunks as line ranges.

mod background;
mod expand;
mod fuse;
mod hybrid;
mod identifier;
mod linked;
mod prior;
pub mod progress;
mod promise;
mod rank;
pub(crate) mod rerank;
mod strategy;

pub use fuse::{COSINE_ALONE, Signals, WEIGHTS, Weights, fuse};
pub use hybrid::{Indexed, hits};
pub use prior::{SHORT_CHUNK_LINES, SHORT_DEMOTION, TEST_DEMOTION, demotion, is_test};
pub use rank::{Hit, top};

use crate::cache::FileCache;
use crate::cache_dir::CacheDir;
use crate::embed::Embedder;
use crate::index::Index;
use crate::lexical::{DiskTerms, Lexicon, MemoTerms, query_terms};
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::render;
use crate::repo::{Repo, RepoSource, Root};
use crate::scope;
use crate::vectors::DiskVectors;
use anyhow::{Result, bail};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many chunks an answer lists.
pub const TOP: usize = 10;
/// How long a search may spend embedding files nobody indexed yet; the
/// rest are counted and `codeglance index` is suggested.
pub const INLINE_BUDGET: Duration = Duration::from_secs(3);

pub struct Search {
    worker: background::Worker,
    source: Box<dyn RepoSource>,
    index: Index,
    lexicon: Lexicon,
    budget: Duration,
}

/// The best chunks of one search, best first, and how many files of the
/// scope were left out for not being indexed in time.
#[derive(Debug, Clone, PartialEq)]
pub struct Ranked {
    pub hits: Vec<Hit>,
    pub unindexed: usize,
}

/// What `codeglance index` did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct IndexReport {
    pub files: usize,
    /// Files embedded now; the others were cached.
    pub embedded: usize,
    pub chunks: usize,
    /// Exact input matches recovered while rebuilding changed files.
    pub reused_chunks: usize,
}

impl Search {
    pub fn new(
        source: Box<dyn RepoSource>,
        index: Index,
        lexicon: Lexicon,
        budget: Duration,
    ) -> Search {
        Search {
            worker: Default::default(),
            source,
            index,
            lexicon,
            budget,
        }
    }

    /// Search over `root` with every cache on disk, the terms also in memory
    /// and the vectors in the folder its worktrees share.
    pub fn standard(root: &Root, embedder: Arc<dyn Embedder>) -> Search {
        Search::kept_in(root, embedder, &root.cache(), &root.shared_cache())
    }

    /// `standard` with its caches in `cache` and its vectors in `vectors`,
    /// for a run that must not fill the user's own (`codeglance eval`).
    pub fn kept_in(
        root: &Root,
        embedder: Arc<dyn Embedder>,
        cache: &CacheDir,
        vectors: &CacheDir,
    ) -> Search {
        let outlines = || Outlines::new(Box::new(FileCache::new(cache)), Outliners::code());
        let vectors = DiskVectors::new(vectors);
        let index = Index::new(outlines(), Arc::new(vectors), embedder);
        let terms = MemoTerms::new(DiskTerms::new(cache));
        let lexicon = Lexicon::new(outlines(), Arc::new(terms));
        Search::new(root.source(), index, lexicon, INLINE_BUDGET)
    }

    /// The answer of `search_code` and `codeglance search`.
    pub fn search(&self, query: &str, target: Option<&str>) -> Result<String> {
        let ranked = self.ranked(query, target, WEIGHTS)?;
        Ok(render::search_hits(&ranked.hits, ranked.unindexed))
    }

    /// The first match and a bounded graph from the same repository scan.
    pub fn with_context(&self, query: &str, target: Option<&str>) -> Result<String> {
        self.context_at(query, target, 3, &[])
    }

    pub fn context_at(
        &self,
        query: &str,
        target: Option<&str>,
        depth: usize,
        seen: &[String],
    ) -> Result<String> {
        self.context_tracking(query, target, depth, seen, &mut Default::default())
    }

    pub fn task(
        &self,
        query: &str,
        target: Option<&str>,
        depth: usize,
        seen: &[String],
    ) -> Result<String> {
        self.context_tracking(
            query,
            target,
            depth,
            seen,
            &mut crate::tools::Delivery {
                task: true,
                ..Default::default()
            },
        )
    }

    pub(crate) fn context_tracking(
        &self,
        query: &str,
        target: Option<&str>,
        depth: usize,
        seen: &[String],
        issued: &mut crate::tools::Delivery,
    ) -> Result<String> {
        let depth = depth.clamp(1, crate::review::CHAIN_DEPTH_MAX);
        let repo = self.source.scan()?;
        let ranked = self.rank(&repo, query, target, WEIGHTS, true, TOP)?;
        let mut answer =
            render::search_hits(&ranked.hits[..ranked.hits.len().min(3)], ranked.unindexed);
        if let Some(hit) = ranked.hits.first() {
            answer.push_str("\n\n");
            answer.push_str(
                &crate::review::context::render(
                    &repo,
                    &self.index.outlines,
                    hit,
                    query,
                    depth,
                    seen,
                    issued,
                )
                .unwrap_or_else(|_| "Context unavailable for this match".to_owned()),
            );
        }
        Ok(answer)
    }

    /// The best chunks for `query` under `weights`, the formula
    /// (`WEIGHTS`) or another arm of an evaluation. The budget starts once
    /// the question is embedded, so loading the model on the first search
    /// does not use it up.
    pub fn ranked(&self, query: &str, target: Option<&str>, weights: Weights) -> Result<Ranked> {
        self.rank(&self.source.scan()?, query, target, weights, true, TOP)
    }

    /// No document embedding during a prompt hook. A missing vector makes
    /// the whole result unsuitable for a suggestion, even on a dirty tree.
    pub fn ranked_existing(&self, query: &str) -> Result<Ranked> {
        self.rank(&self.source.scan()?, query, None, WEIGHTS, false, TOP)
    }

    pub(crate) fn rank(
        &self,
        repo: &Repo,
        query: &str,
        target: Option<&str>,
        weights: Weights,
        build: bool,
        limit: usize,
    ) -> Result<Ranked> {
        let query = query.trim();
        if query.is_empty() {
            bail!("say what the code you are looking for does");
        }
        let paths = self.paths(repo, target)?;
        let embedded = if build {
            Some((self.index.embed_query(query)?, Instant::now()))
        } else {
            None
        };
        let mut files = Vec::new();
        let mut missing = Vec::new();
        for path in paths {
            match self.index.cached(repo, &path)? {
                Some(vectors) => files.push((path, vectors)),
                None => missing.push(path),
            }
        }
        if !build && (!missing.is_empty() || files.is_empty()) {
            return Ok(Ranked {
                hits: Vec::new(),
                unindexed: missing.len(),
            });
        }
        let (wanted, started) = match embedded {
            Some(pair) => pair,
            None => (self.index.embed_query(query)?, Instant::now()),
        };
        let question = query_terms(query);
        let mut unindexed = 0;
        for path in promise::promising_first(repo, missing, query) {
            if started.elapsed() < self.budget {
                let vectors = self.index.build(repo, &path)?;
                files.push((path, vectors));
            } else {
                unindexed += 1;
            }
        }
        let indexed = files
            .into_iter()
            .map(|(path, vectors)| {
                let terms = self.lexicon.terms(repo, &path, vectors.spans().len())?;
                Ok(Indexed {
                    path,
                    vectors,
                    terms,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let strategy = if weights == WEIGHTS {
            strategy::Strategy::choose(query)
        } else {
            strategy::Strategy::Direct
        };
        let mut hits = hybrid::rank_chunks(
            &wanted,
            &question,
            &indexed,
            weights,
            strategy.pool(limit),
            query,
        );
        if weights == WEIGHTS && query.split_whitespace().nth(5).is_some() {
            // A failed second embedding leaves the complete first pass intact.
            let _ = rerank::refine(|q| self.index.embed_query(q), query, &indexed, &mut hits);
        }
        if weights == WEIGHTS {
            expand::apply(query, &mut hits);
            linked::apply(repo, &self.index.outlines, query, &mut hits);
        }
        strategy.refine(repo, query, &indexed, &mut hits);
        hits.truncate(limit);
        self.worker.start(self, repo);
        Ok(Ranked { hits, unindexed })
    }

    /// Embeds (and counts the words of) every file of the scope that is
    /// not cached yet; `progress(done, total)` after each file.
    pub fn index(
        &self,
        target: Option<&str>,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<IndexReport> {
        let repo = self.source.scan()?;
        let paths = self.paths(&repo, target)?;
        let mut report = IndexReport {
            files: paths.len(),
            ..IndexReport::default()
        };
        for (done, path) in paths.iter().enumerate() {
            let one = self.ensure_indexed(&repo, path)?;
            report.embedded += one.embedded;
            report.reused_chunks += one.reused_chunks;
            report.chunks += one.chunks;
            progress(done + 1, paths.len());
        }
        Ok(report)
    }

    fn ensure_indexed(&self, repo: &Repo, path: &str) -> Result<IndexReport> {
        let mut report = IndexReport {
            files: 1,
            ..Default::default()
        };
        let vectors = match self.index.cached(repo, path)? {
            Some(v) => v,
            None => {
                let (v, reused) = self.index.build_counted(repo, path)?;
                report.reused_chunks = reused;
                report.embedded = usize::from(reused == 0 || reused < v.spans().len());
                v
            }
        };
        report.chunks = vectors.spans().len();
        self.lexicon.terms(repo, path, report.chunks)?;
        Ok(report)
    }

    fn paths(&self, repo: &Repo, target: Option<&str>) -> Result<Vec<String>> {
        let mut paths = scope::paths(repo, target)?;
        paths.retain(|path| self.index.reads(path));
        Ok(paths)
    }
}
