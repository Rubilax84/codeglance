//! Search over session transcripts: the command, path, number or decision
//! a compaction left out of the context, or an earlier session did, found
//! by its words and printed whole. Words alone: the code model's sense of
//! meaning ranked a conversation worse than its words did, and slower.
//!
//! `handoff` keeps the summary of a compaction on its way from one hook to
//! the next and `terms` the words of each session, both in the session's
//! folder (`session_dir`); `project` finds a project's sessions and
//! `session` reads one for a search across them; `render` writes the
//! answers.

mod across;
pub mod handoff;
pub mod project;
pub mod render;
mod session;
pub(crate) mod session_dir;
mod terms;

use crate::lexical::{Bag, query_terms, scores};
use crate::transcript::{self, Entry};
use anyhow::{Result, bail};
pub use session::Session;
pub use session_dir::{drop_older_formats, prune};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where each session's folder is kept, under the home directory.
pub const SESSIONS_DIR: &str = ".cache/codeglance/sessions";
pub const TOP: usize = 10;
/// How long a session's folder (its words) outlives its last write: past
/// the half year a transcript can be kept, so the words of an old session
/// are not read again every month.
pub const SESSIONS_KEPT: Duration = Duration::from_secs(200 * 24 * 60 * 60);
/// How many of a project's latest sessions a search reads even past its
/// budget: they are the ones that change, so their kept words are stale.
pub const LATEST_SESSIONS: usize = 10;
/// The first part of an entry that is searched: a tool result can be
/// megabytes, and what it is about is said near its start.
const INDEXED_BYTES: usize = 4096;
const HOME_ENV: &str = "HOME";

pub struct Recall {
    sessions: PathBuf,
}

impl Recall {
    pub fn new(sessions: PathBuf) -> Self {
        Recall { sessions }
    }

    /// Words kept under `sessions_dir()`; without a home directory, none
    /// kept: every search reads the transcripts.
    pub fn standard() -> Self {
        Recall::new(sessions_dir().unwrap_or_default())
    }

    /// The entries of the transcript at `path` closest to `query`.
    pub fn search(&self, path: &Path, query: &str, limit: usize) -> Result<String> {
        let query = asked(query)?;
        let path = transcript::allowed(path)?;
        let entries = transcript::entries(&std::fs::read_to_string(&path)?);
        let found = rank(&entries, query, limit);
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
}

/// The `limit` entries that share a word with `query`, best first; ties
/// keep the transcript's order.
pub fn rank<'a>(entries: &'a [Entry], query: &str, limit: usize) -> Vec<&'a Entry> {
    let bags: Vec<Bag> = entries.iter().map(|entry| bag(&entry.text)).collect();
    best(&scores(&query_terms(query), &bags), limit)
        .into_iter()
        .map(|at| &entries[at])
        .collect()
}

/// The words of an entry, as every search counts them.
fn bag(text: &str) -> Bag {
    Bag::of_text(indexed(text))
}

/// The indexes of the `limit` best scores above nothing, best first; ties
/// keep their order.
fn best(scores: &[f32], limit: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len()).filter(|&i| scores[i] > 0.0).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    order.truncate(limit);
    order
}

/// `query` trimmed, refused when nothing is left.
fn asked(query: &str) -> Result<&str> {
    let query = query.trim();
    if query.is_empty() {
        bail!("say what you are looking for: a command, a file, a decision");
    }
    Ok(query)
}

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

/// The start of `text` that is searched, cut at a character boundary.
pub(crate) fn indexed(text: &str) -> &str {
    let mut end = text.len().min(INDEXED_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
