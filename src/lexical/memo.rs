//! Terms kept in memory in front of another cache: the MCP server searches
//! many times with the same files, and opening thousands of small entries
//! costs more than scoring them.

use super::{FileTerms, TermCache};
use std::collections::HashMap;
use std::sync::Mutex;

/// Past this many entries (files and their old versions) the memory is
/// emptied and filled again from the cache behind it, so a server that
/// runs for weeks over a changing repository stays bounded.
pub const MEMO_ENTRIES: usize = 100_000;

pub struct MemoTerms<C> {
    inner: C,
    limit: usize,
    entries: Mutex<HashMap<(String, String), FileTerms>>,
}

impl<C: TermCache> MemoTerms<C> {
    pub fn new(inner: C) -> MemoTerms<C> {
        MemoTerms::with_limit(inner, MEMO_ENTRIES)
    }

    pub fn with_limit(inner: C, limit: usize) -> MemoTerms<C> {
        MemoTerms {
            inner,
            limit,
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn remember(&self, key: (String, String), terms: &FileTerms) {
        if let Ok(mut entries) = self.entries.lock() {
            if entries.len() >= self.limit {
                entries.clear();
            }
            entries.insert(key, terms.clone());
        }
    }
}

impl<C: TermCache> TermCache for MemoTerms<C> {
    fn get(&self, space: &str, sha: &str) -> Option<FileTerms> {
        let key = (space.to_owned(), sha.to_owned());
        if let Some(hit) = self.entries.lock().ok()?.get(&key) {
            return Some(hit.clone());
        }
        let terms = self.inner.get(space, sha)?;
        self.remember(key, &terms);
        Some(terms)
    }

    fn put(&self, space: &str, sha: &str, terms: &FileTerms) {
        self.inner.put(space, sha, terms);
        self.remember((space.to_owned(), sha.to_owned()), terms);
    }
}
