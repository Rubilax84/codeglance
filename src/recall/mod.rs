//! Search over one session transcript: the command, path, number or
//! decision a compaction left out of the context, found by its words and,
//! where the model runs, by what it means; then printed whole.
//!
//! `vectors` keeps the embedded entries of each session, `handoff` the
//! summary of a compaction on its way from one hook to the next, both in
//! the session's folder (`session_dir`); `render` writes the answers.

pub mod handoff;
pub mod render;
mod session_dir;
pub mod vectors;

use crate::embed::Embedder;
use crate::lexical::{Bag, query_terms, scores};
use crate::search::{Signals, Weights, fuse};
use crate::transcript::{self, Entry};
use anyhow::{Result, bail};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vectors::{Key, SessionVectors};

/// Where the vectors of sessions are kept, under the home directory.
pub const SESSIONS_DIR: &str = ".cache/codeglance/sessions";
pub const TOP: usize = 10;
/// The first part of an entry that is searched: a tool result can be
/// megabytes, and what it is about is said near its start.
const INDEXED_BYTES: usize = 4096;
/// A transcript is words a model and a person wrote, where a name, a path
/// or a hash is the surest sign of the entry: its words count twice the
/// cosine's spread.
const WEIGHTS: Weights = Weights {
    chunk_words: 2.0,
    file_words: 0.0,
    demotion: 0.0,
};
const EMBED_BATCH: usize = 16;
const HOME_ENV: &str = "HOME";

pub struct Recall {
    embedder: Option<Arc<dyn Embedder>>,
    sessions: PathBuf,
    /// How long one search may embed entries not embedded yet; the rest
    /// rank by their words alone until a later search embeds them.
    budget: Duration,
}

impl Recall {
    pub fn new(embedder: Option<Arc<dyn Embedder>>, sessions: PathBuf, budget: Duration) -> Self {
        Recall {
            embedder,
            sessions,
            budget,
        }
    }

    /// Vectors under `sessions_dir()`; without a home directory, words
    /// alone.
    pub fn standard(embedder: Option<Arc<dyn Embedder>>, budget: Duration) -> Self {
        match sessions_dir() {
            Some(sessions) => Recall::new(embedder, sessions, budget),
            None => Recall::new(None, PathBuf::new(), budget),
        }
    }

    pub fn sessions(&self) -> &Path {
        &self.sessions
    }

    /// The entries of the transcript at `path` closest to `query`.
    pub fn search(&self, path: &Path, query: &str, limit: usize) -> Result<String> {
        let query = query.trim();
        if query.is_empty() {
            bail!("say what you are looking for: a command, a file, a decision");
        }
        let path = transcript::allowed(path)?;
        let entries = transcript::entries(&std::fs::read_to_string(&path)?);
        let found = self.rank(&session_name(&path), &entries, query, limit);
        Ok(render::hits(&found, &path))
    }

    /// The entries numbered `numbers`, whole.
    pub fn show(&self, path: &Path, numbers: &[usize]) -> Result<String> {
        let path = transcript::allowed(path)?;
        let entries = transcript::entries(&std::fs::read_to_string(&path)?);
        let shown = numbers
            .iter()
            .map(|&number| match entries.get(number.wrapping_sub(1)) {
                Some(entry) => Ok(entry),
                None => bail!("no entry #{number}: the transcript has {}", entries.len()),
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(render::whole(&shown))
    }

    /// The `limit` entries that score above nothing, best first; ties keep
    /// the transcript's order.
    pub fn rank<'a>(
        &self,
        session: &str,
        entries: &'a [Entry],
        query: &str,
        limit: usize,
    ) -> Vec<&'a Entry> {
        let texts = indexed_texts(entries);
        let bags: Vec<Bag> = texts.iter().map(|text| Bag::of_text(text)).collect();
        let words = scores(&query_terms(query), &bags);
        let dense = self.dense(session, &texts, query);
        let none = vec![0.0; entries.len()];
        let kept = vec![false; entries.len()];
        let scored = fuse(
            &Signals {
                dense: &dense,
                chunk_words: &words,
                file_words: &none,
                demoted: &kept,
            },
            WEIGHTS,
        );
        let mut order: Vec<usize> = (0..entries.len()).filter(|&i| scored[i] > 0.0).collect();
        order.sort_by(|&a, &b| scored[b].total_cmp(&scored[a]));
        order.into_iter().take(limit).map(|i| &entries[i]).collect()
    }

    /// Embeds, within the budget, the entries of the session not embedded
    /// yet, so that a search after it, given less time, ranks them by
    /// meaning too. Nothing without a model.
    pub fn warm(&self, session: &str, entries: &[Entry]) {
        if let Some(embedder) = &self.embedder {
            self.embedded(embedder.as_ref(), session, &indexed_texts(entries));
        }
    }

    /// The cosine of every text with the query. All zero - words alone
    /// rank - without a model, when it fails, or while any text is not
    /// embedded yet: the cosines of a part of the session would outrank the
    /// words of the rest.
    fn dense(&self, session: &str, texts: &[&str], query: &str) -> Vec<f32> {
        let none = || vec![0.0; texts.len()];
        let Some(embedder) = &self.embedder else {
            return none();
        };
        let Ok(wanted) = embedder.embed_query(query) else {
            return none();
        };
        let known = self.embedded(embedder.as_ref(), session, texts);
        texts
            .iter()
            .map(|text| known.get(&vectors::key(text)).map(|v| dot(&wanted, v)))
            .collect::<Option<Vec<f32>>>()
            .unwrap_or_else(none)
    }

    /// The vectors kept for the session, with the texts they lack embedded
    /// as far as the budget goes.
    fn embedded(
        &self,
        embedder: &dyn Embedder,
        session: &str,
        texts: &[&str],
    ) -> HashMap<Key, Vec<f32>> {
        let store = SessionVectors::new(&self.sessions, session, embedder.id(), embedder.dims());
        let mut known = store.load();
        self.embed_missing(embedder, &store, &mut known, texts);
        known
    }

    /// Embeds the texts `known` lacks, in batches, until the budget is
    /// spent, and keeps what it embedded.
    fn embed_missing(
        &self,
        embedder: &dyn Embedder,
        store: &SessionVectors,
        known: &mut HashMap<Key, Vec<f32>>,
        texts: &[&str],
    ) {
        let started = Instant::now();
        let mut queued = std::collections::HashSet::new();
        let missing: Vec<&str> = texts
            .iter()
            .copied()
            .filter(|text| {
                let key = vectors::key(text);
                !known.contains_key(&key) && queued.insert(key)
            })
            .collect();
        for batch in missing.chunks(EMBED_BATCH) {
            if started.elapsed() >= self.budget {
                break;
            }
            let Ok(vectors) = embedder.embed_code(batch) else {
                break;
            };
            let embedded: Vec<(Key, Vec<f32>)> = batch
                .iter()
                .map(|text| vectors::key(text))
                .zip(vectors)
                .collect();
            store.append(&embedded);
            known.extend(embedded);
        }
    }
}

/// The folder a transcript's vectors are kept in: its file name, which
/// Claude Code makes the session id.
/// `$HOME/.cache/codeglance/sessions`, or `None` without a home directory.
pub fn sessions_dir() -> Option<PathBuf> {
    std::env::var_os(HOME_ENV).map(|home| PathBuf::from(home).join(SESSIONS_DIR))
}

pub fn session_name(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn indexed_texts(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| indexed(&entry.text)).collect()
}

/// The start of `text` that is searched, cut at a character boundary.
fn indexed(text: &str) -> &str {
    let mut end = text.len().min(INDEXED_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
