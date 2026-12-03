//! Outlines kept by the blob id of the content they were read from.

use crate::outline::Outline;
use crate::store::BlobStore;
pub use crate::store::{CACHE_DIR, PRUNE_AGE, PRUNE_DAYS, TOOL_DIR};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

/// Raised whenever what an outline holds changes shape or meaning.
pub const FORMAT_VERSION: &str = "v2";
/// The folders of the formats before it: never read again, removed whole.
pub const OLDER_FORMATS: &[&str] = &["v1"];
const ENTRY_EXTENSION: &str = "json";

pub trait OutlineCache: Send + Sync {
    fn get(&self, sha: &str) -> Option<Outline>;
    /// Best effort: a cache that cannot be written only costs a re-parse.
    fn put(&self, sha: &str, outline: &Outline);
}

/// `<root>/.agent-cache/codeglance/v2/<sha[0..2]>/<sha>.json`.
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

impl OutlineCache for FileCache {
    fn get(&self, sha: &str) -> Option<Outline> {
        let bytes = self.store.read(sha, ENTRY_EXTENSION)?;
        serde_json::from_slice(&bytes).ok()
    }

    fn put(&self, sha: &str, outline: &Outline) {
        if let Ok(json) = serde_json::to_vec(outline) {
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
