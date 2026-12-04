//! Search over session transcripts: the command, path, number or decision
//! a compaction left out of the context, or an earlier session did, found
//! by its words and, where the model runs, by what it means; then printed
//! whole.
//!
//! `vectors` keeps the embedded entries of each session, `handoff` the
//! summary of a compaction on its way from one hook to the next, both in
//! the session's folder (`session_dir`); `project` finds a project's
//! sessions and `session` reads one for a search across them; `render`
//! writes the answers.

pub mod handoff;
pub mod project;
pub mod render;
mod session;
pub(crate) mod session_dir;
pub mod vectors;

use crate::embed::Embedder;
use crate::lexical::{Bag, query_terms, scores};
use crate::search::{Signals, Weights, fuse};
use crate::transcript::{self, Entry};
use anyhow::{Result, bail};
pub use session::Session;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vectors::{Key, SessionVectors};

/// Where the vectors of sessions are kept, under the home directory.
pub const SESSIONS_DIR: &str = ".cache/codeglance/sessions";
pub const TOP: usize = 10;
/// How many of a project's latest sessions a search without a transcript
/// reads: enough to reach the work of the last days, few enough to read in
/// a second or two.
pub const LATEST_SESSIONS: usize = 10;
/// The first part of an entry that is searched: a tool result can be
/// megabytes, and what it is about is said near its start.
const INDEXED_BYTES: usize = 4096;
/// A transcript is words a model and a person wrote, where a name, a path
/// or a hash is the surest sign of the entry: its words count twice the
/// cosine's spread.
const WEIGHTS: Weights = Weights {
    chunk_words: 2.0,
    file_words: 0.0,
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
        let query = asked(query)?;
        let path = transcript::allowed(path)?;
        let entries = transcript::entries(&std::fs::read_to_string(&path)?);
        let found = self.rank(&session_name(&path), &entries, query, limit);
        Ok(render::hits(&found, &path))
    }

    /// The entries of the transcripts at `paths` closest to `query`, across
    /// them all. One that cannot be read is left out, as a broken
    /// repository is from a folder of them.
    pub fn search_sessions(&self, paths: &[PathBuf], query: &str, limit: usize) -> Result<String> {
        let query = asked(query)?;
        let sessions: Vec<Session> = paths
            .iter()
            .filter_map(|path| Session::read(path).ok())
            .collect();
        let groups: Vec<(&str, &[Entry])> = sessions
            .iter()
            .map(|session| (session.name.as_str(), session.entries.as_slice()))
            .collect();
        let found: Vec<(&Session, &Entry)> = self
            .ranked(&groups, query, limit)
            .into_iter()
            .map(|(group, entry)| (&sessions[group], entry))
            .collect();
        Ok(render::hits_across(&found, sessions.len()))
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
        self.ranked(&[(session, entries)], query, limit)
            .into_iter()
            .map(|(_, entry)| entry)
            .collect()
    }

    /// `rank` over the entries of several sessions as one list, each hit
    /// with the index of its session; ties keep the sessions' order.
    fn ranked<'a>(
        &self,
        groups: &[(&str, &'a [Entry])],
        query: &str,
        limit: usize,
    ) -> Vec<(usize, &'a Entry)> {
        let entries: Vec<(usize, &'a Entry)> = groups
            .iter()
            .enumerate()
            .flat_map(|(group, (_, entries))| entries.iter().map(move |entry| (group, entry)))
            .collect();
        let texts: Vec<&str> = entries
            .iter()
            .map(|(_, entry)| indexed(&entry.text))
            .collect();
        let bags: Vec<Bag> = texts.iter().map(|text| Bag::of_text(text)).collect();
        let words = scores(&query_terms(query), &bags);
        let dense = self.dense(groups, query);
        let none = vec![0.0; entries.len()];
        let scored = fuse(
            &Signals {
                dense: &dense,
                chunk_words: &words,
                file_words: &none,
                demotion: &none,
            },
            WEIGHTS,
        );
        let mut order: Vec<usize> = (0..entries.len()).filter(|&i| scored[i] > 0.0).collect();
        order.sort_by(|&a, &b| scored[b].total_cmp(&scored[a]));
        order.into_iter().take(limit).map(|i| entries[i]).collect()
    }

    /// Embeds, within the budget, the entries of the session not embedded
    /// yet, so that a search after it, given less time, ranks them by
    /// meaning too. Nothing without a model.
    pub fn warm(&self, session: &str, entries: &[Entry]) {
        if let Some(embedder) = &self.embedder {
            let deadline = Instant::now() + self.budget;
            self.embedded(
                embedder.as_ref(),
                session,
                &indexed_texts(entries),
                deadline,
            );
        }
    }

    /// The cosine of every entry of the groups, in order, with the query.
    /// All zero - words alone rank - without a model, when it fails, or
    /// while any entry is not embedded yet: the cosines of a part would
    /// outrank the words of the rest. Every group is embedded within one
    /// budget, the first ones first.
    fn dense(&self, groups: &[(&str, &[Entry])], query: &str) -> Vec<f32> {
        let none = || vec![0.0; groups.iter().map(|(_, entries)| entries.len()).sum()];
        let Some(embedder) = &self.embedder else {
            return none();
        };
        let Ok(wanted) = embedder.embed_query(query) else {
            return none();
        };
        let deadline = Instant::now() + self.budget;
        let known: Vec<_> = groups
            .iter()
            .map(|(session, entries)| {
                let texts = indexed_texts(entries);
                let known = self.embedded(embedder.as_ref(), session, &texts, deadline);
                (texts, known)
            })
            .collect();
        known
            .iter()
            .flat_map(|(texts, known)| {
                texts
                    .iter()
                    .map(|text| known.get(&vectors::key(text)).map(|v| dot(&wanted, v)))
            })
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
        deadline: Instant,
    ) -> HashMap<Key, Vec<f32>> {
        let store = SessionVectors::new(&self.sessions, session, embedder.id(), embedder.dims());
        let mut known = store.load();
        embed_missing(embedder, &store, &mut known, texts, deadline);
        known
    }
}

/// Embeds the texts `known` lacks, in batches, until `deadline`, and keeps
/// what it embedded.
fn embed_missing(
    embedder: &dyn Embedder,
    store: &SessionVectors,
    known: &mut HashMap<Key, Vec<f32>>,
    texts: &[&str],
    deadline: Instant,
) {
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
        if Instant::now() >= deadline {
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

/// `query` trimmed, refused when nothing is left.
fn asked(query: &str) -> Result<&str> {
    let query = query.trim();
    if query.is_empty() {
        bail!("say what you are looking for: a command, a file, a decision");
    }
    Ok(query)
}

/// The folder a transcript's vectors are kept in: its file name, which
/// Claude Code makes the session id.
/// `$HOME/.cache/codeglance/sessions`, or `None` without a home directory.
pub fn sessions_dir() -> Option<PathBuf> {
    std::env::var_os(HOME_ENV).map(|home| PathBuf::from(home).join(SESSIONS_DIR))
}

/// How many characters of a session's name tell it from the others in a
/// list.
const SHORT_NAME_CHARS: usize = 8;

/// The start of a session's name, as lists show it.
pub fn short_name(name: &str) -> String {
    name.chars().take(SHORT_NAME_CHARS).collect()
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
pub(crate) fn indexed(text: &str) -> &str {
    let mut end = text.len().min(INDEXED_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
