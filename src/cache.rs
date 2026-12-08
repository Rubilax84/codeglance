//! Outlines kept by the blob id of the content they were read from.

use crate::outline::Outline;
use crate::store::BlobStore;
pub use crate::store::{CACHE_DIR, PRUNE_AGE, PRUNE_DAYS, TOOL_DIR};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

/// Raised whenever what an entry holds changes shape or meaning.
pub const FORMAT_VERSION: &str = "v5";
/// The folders of the formats before it: never read again, removed whole.
pub const OLDER_FORMATS: &[&str] = &["v1", "v2", "v3", "v4"];
/// Raised whenever the same bytes are outlined differently - an outliner
/// changed, or how `Outlines::parse` reads a file - so the entries made
/// before are outlined again. A release that changes neither keeps them
/// all: `tests/outliner_version.rs` holds this to what the samples become.
pub const OUTLINER_VERSION: &str = "outliners-3";
const ENTRY_EXTENSION: &str = "json";

pub trait OutlineCache: Send + Sync {
    fn get(&self, sha: &str) -> Option<Outline>;
    /// Best effort: a cache that cannot be written only costs a re-parse.
    fn put(&self, sha: &str, outline: &Outline);
}

/// `<root>/.agent-cache/codeglance/<FORMAT_VERSION>/<sha[0..2]>/<sha>.json`.
pub struct FileCache {
    store: BlobStore,
}

impl FileCache {
    pub fn new(root: &Path) -> FileCache {
        FileCache {
            store: BlobStore::new(root, FORMAT_VERSION),
        }
    }

    /// Removes the older formats' folders, then the entries (and abandoned
    /// temp files) not written for `age`; returns how many entries went.
    pub fn prune(&self, age: Duration) -> usize {
        for folder in OLDER_FORMATS {
            self.store.drop_sibling(folder);
        }
        self.store.prune(age)
    }
}

/// An outline on disk with the outliners' version that made it.
#[derive(Serialize, Deserialize)]
struct Entry {
    by: String,
    outline: Outline,
}

impl OutlineCache for FileCache {
    fn get(&self, sha: &str) -> Option<Outline> {
        let bytes = self.store.read(sha, ENTRY_EXTENSION)?;
        let entry: Entry = serde_json::from_slice(&bytes).ok()?;
        (entry.by == OUTLINER_VERSION).then_some(entry.outline)
    }

    fn put(&self, sha: &str, outline: &Outline) {
        let entry = Entry {
            by: OUTLINER_VERSION.to_owned(),
            outline: outline.clone(),
        };
        if let Ok(json) = serde_json::to_vec(&entry) {
            self.store.write(sha, ENTRY_EXTENSION, &json);
        }
    }
}

/// For tests and for a run that must leave nothing on disk.
#[derive(Default)]
pub struct MemoryCache {
    entries: Mutex<HashMap<String, Outline>>,
}

impl OutlineCache for MemoryCache {
    fn get(&self, sha: &str) -> Option<Outline> {
        self.entries.lock().ok()?.get(sha).cloned()
    }

    fn put(&self, sha: &str, outline: &Outline) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(sha.to_owned(), outline.clone());
        }
    }
}

/// The outlines most often asked for stay in memory too: a server answers
/// many calls over the same files, and every call read each entry from disk
/// again. Past `REMEMBERED` entries the memory starts over.
pub struct Remembered {
    memory: Mutex<HashMap<String, Outline>>,
    behind: Box<dyn OutlineCache>,
}

/// A few thousand bytes an outline: some tens of megabytes at most. A
/// repository of more files than this is read from disk as before.
pub const REMEMBERED: usize = 10_000;

impl Remembered {
    pub fn new(behind: Box<dyn OutlineCache>) -> Remembered {
        Remembered {
            memory: Mutex::new(HashMap::new()),
            behind,
        }
    }

    fn remember(&self, sha: &str, outline: &Outline) {
        let mut memory = self.memory.lock().unwrap_or_else(|e| e.into_inner());
        if memory.len() >= REMEMBERED {
            memory.clear();
        }
        memory.insert(sha.to_owned(), outline.clone());
    }
}

impl OutlineCache for Remembered {
    fn get(&self, sha: &str) -> Option<Outline> {
        let known = self
            .memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(sha)
            .cloned();
        if known.is_some() {
            return known;
        }
        let outline = self.behind.get(sha)?;
        self.remember(sha, &outline);
        Some(outline)
    }

    fn put(&self, sha: &str, outline: &Outline) {
        self.behind.put(sha, outline);
        self.remember(sha, outline);
    }
}
