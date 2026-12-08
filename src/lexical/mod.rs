//! The words of the code, for the half of a search that matches what the
//! question literally says: `words` splits text the way identifiers are
//! written, `terms` counts them per chunk, `bm25` scores chunks and files
//! against a question, and `Lexicon` keeps each file's counts by blob id
//! (on disk, and in memory for a server through `MemoTerms`).

mod bm25;
pub(crate) mod codec;
mod memo;
mod terms;
mod words;

pub use bm25::{Document, Merged, scores};
pub use memo::{MEMO_ENTRIES, MemoTerms};
pub use terms::{Bag, FileTerms, Term, query_terms, term};
pub use words::words;

use crate::chunk::CHUNKER_VERSION;
use crate::index::chunks_of;
use crate::outlines::{Outlines, commits_a_cache};
use crate::repo::Repo;
use crate::store::BlobStore;
use anyhow::Result;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Raised whenever how text becomes terms changes: part of every key.
pub const WORDS_VERSION: u32 = 2;
/// Raised whenever the entry format changes.
pub const TERMS_FOLDER: &str = "terms-v1";
const ENTRY_EXTENSION: &str = "terms";

pub trait TermCache: Send + Sync {
    /// The terms of the blob `sha` in `space`; a corrupt entry is a miss.
    fn get(&self, space: &str, sha: &str) -> Option<FileTerms>;
    /// Best effort: a cache that cannot be written only costs a re-count.
    fn put(&self, space: &str, sha: &str, terms: &FileTerms);
}

/// `<root>/.agent-cache/codeglance/terms-v1/<sha[0..2]>/<sha>.<space>.terms`.
pub struct DiskTerms {
    store: BlobStore,
}

impl DiskTerms {
    pub fn new(root: &Path) -> DiskTerms {
        DiskTerms {
            store: BlobStore::new(root, TERMS_FOLDER),
        }
    }

    /// Removes entries of every space not written for `age`.
    pub fn prune(&self, age: Duration) -> usize {
        self.store.prune(age)
    }
}

fn suffix(space: &str) -> String {
    format!("{space}.{ENTRY_EXTENSION}")
}

impl TermCache for DiskTerms {
    fn get(&self, space: &str, sha: &str) -> Option<FileTerms> {
        codec::decode(&self.store.read(sha, &suffix(space))?)
    }

    fn put(&self, space: &str, sha: &str, terms: &FileTerms) {
        if let Some(bytes) = codec::encode(terms) {
            self.store.write(sha, &suffix(space), &bytes);
        }
    }
}

/// For tests and for a run that must leave nothing on disk.
#[derive(Default)]
pub struct MemoryTerms {
    entries: Mutex<HashMap<(String, String), FileTerms>>,
}

impl TermCache for MemoryTerms {
    fn get(&self, space: &str, sha: &str) -> Option<FileTerms> {
        let key = (space.to_owned(), sha.to_owned());
        self.entries.lock().ok()?.get(&key).cloned()
    }

    fn put(&self, space: &str, sha: &str, terms: &FileTerms) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert((space.to_owned(), sha.to_owned()), terms.clone());
        }
    }
}

/// The terms of one known file: from the cache by its blob id, or cut
/// into chunks and counted now (no model involved, so never budgeted).
pub struct Lexicon {
    outlines: Outlines,
    cache: Arc<dyn TermCache>,
    space: String,
}

impl Lexicon {
    pub fn new(outlines: Outlines, cache: Arc<dyn TermCache>) -> Lexicon {
        Lexicon {
            outlines,
            cache,
            space: format!("words{WORDS_VERSION}.chunks{CHUNKER_VERSION}"),
        }
    }

    pub fn space(&self) -> &str {
        &self.space
    }

    /// The terms of `path`, which has `chunks` chunks: an entry of another
    /// length belongs to another cut and is a miss. A cache the repository
    /// commits is neither read nor written.
    pub fn terms(&self, repo: &Repo, path: &str, chunks: usize) -> Result<FileTerms> {
        let trusted = !commits_a_cache(repo);
        if trusted
            && let Some(terms) = self.cache.get(&self.space, &repo.blob_id(path)?)
            && terms.bags().len() == chunks
        {
            return Ok(terms);
        }
        let (sha, cut) = chunks_of(&self.outlines, repo, path)?;
        let terms = FileTerms::of(path, &cut);
        if trusted {
            self.cache.put(&self.space, &sha, &terms);
        }
        Ok(terms)
    }
}
