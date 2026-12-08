//! The regions of each blob, read once: on disk beside the outlines, or in
//! memory for a test.

use super::{Regions, read};
use crate::hash::blob_sha1;
use crate::outline::Outliners;
use crate::outlines::{MAX_PARSE_BYTES, commits_a_cache};
use crate::repo::{Blob, Repo};
use crate::store::BlobStore;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

/// Raised whenever what an entry holds, or how a file is read into one,
/// changes.
pub const REGIONS_FOLDER: &str = "regions-v2";
const ENTRY_EXTENSION: &str = "regions.json";

pub trait RegionCache: Send + Sync {
    /// A corrupt entry is a miss.
    fn get(&self, sha: &str) -> Option<Regions>;
    /// Best effort: a cache that cannot be written only costs a re-parse.
    fn put(&self, sha: &str, regions: &Regions);
}

/// `<root>/.agent-cache/codeglance/regions-v2/<sha[0..2]>/<sha>.regions.json`.
pub struct DiskRegions {
    store: BlobStore,
}

impl DiskRegions {
    pub fn new(root: &Path) -> DiskRegions {
        DiskRegions {
            store: BlobStore::new(root, REGIONS_FOLDER),
        }
    }

    /// Removes the entries not read or written for `age`.
    pub fn prune(&self, age: Duration) -> usize {
        self.store.prune(age)
    }
}

impl RegionCache for DiskRegions {
    fn get(&self, sha: &str) -> Option<Regions> {
        serde_json::from_slice(&self.store.read(sha, ENTRY_EXTENSION)?).ok()
    }

    fn put(&self, sha: &str, regions: &Regions) {
        if let Ok(json) = serde_json::to_vec(regions) {
            self.store.write(sha, ENTRY_EXTENSION, &json);
        }
    }
}

/// For tests and for a run that must leave nothing on disk.
#[derive(Default)]
pub struct MemoryRegions {
    entries: Mutex<HashMap<String, Regions>>,
}

impl RegionCache for MemoryRegions {
    fn get(&self, sha: &str) -> Option<Regions> {
        self.entries.lock().ok()?.get(sha).cloned()
    }

    fn put(&self, sha: &str, regions: &Regions) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(sha.to_owned(), regions.clone());
        }
    }
}

/// The regions of a known file, by the grammar of the outliner that reads
/// its path.
pub struct CodeRegions {
    cache: Box<dyn RegionCache>,
    outliners: Outliners,
}

impl CodeRegions {
    pub fn new(cache: Box<dyn RegionCache>, outliners: Outliners) -> CodeRegions {
        CodeRegions { cache, outliners }
    }

    /// The regions of `path`, whose content is `bytes`; `None` when no
    /// grammar reads it, or it is past `MAX_PARSE_BYTES`.
    pub fn of(&self, repo: &Repo, path: &str, bytes: &[u8]) -> Option<Regions> {
        let grammar = self.outliners.grammar(path)?;
        if bytes.len() > MAX_PARSE_BYTES {
            return None;
        }
        let sha = match repo.blob(path) {
            Some(Blob::Indexed(sha)) => sha.clone(),
            _ => blob_sha1(bytes),
        };
        let trusted = !commits_a_cache(repo);
        if trusted && let Some(hit) = self.cache.get(&sha) {
            return Some(hit);
        }
        let regions = read(&grammar, &String::from_utf8_lossy(bytes));
        if trusted {
            self.cache.put(&sha, &regions);
        }
        Some(regions)
    }

    /// The regions of a known file by its path: a barrel an import passes
    /// through, which no name of the search stands in. A clean file found
    /// in the cache is not read.
    pub fn of_path(&self, repo: &Repo, path: &str) -> Option<Regions> {
        self.outliners.grammar(path)?;
        if let Some(Blob::Indexed(sha)) = repo.blob(path)
            && !commits_a_cache(repo)
            && let Some(hit) = self.cache.get(sha)
        {
            return Some(hit);
        }
        let bytes = repo.read(path).ok()?;
        self.of(repo, path, &bytes)
    }
}
