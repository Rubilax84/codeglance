//! Vectors on disk beside the outlines, one file per blob and space.

use super::{FileVectors, VectorCache, codec};
use crate::cache_dir::CacheDir;
use crate::hash::sha256;
use crate::store::BlobStore;
use std::time::Duration;

/// Raised whenever the entry format changes.
pub const VECTORS_FOLDER: &str = "vectors-v1";
const ENTRY_EXTENSION: &str = "vec";

/// `<cache>/vectors-v1/<sha[0..2]>/<sha>.<space>.vec`.
pub struct DiskVectors {
    store: BlobStore,
}

impl DiskVectors {
    pub fn new(cache: &CacheDir) -> DiskVectors {
        DiskVectors {
            store: BlobStore::new(cache, VECTORS_FOLDER),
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

impl VectorCache for DiskVectors {
    // This pointer can lag behind a checkout or a concurrent writer.
    // Only exact input hashes, never positions or names, authorize reuse.
    fn previous(&self, space: &str, path: &str) -> Option<(FileVectors, Vec<String>)> {
        let bytes = self
            .store
            .read(&sha256(path.as_bytes()), &format!("{space}.rows"))?;
        let (checksum, body) = bytes.split_at_checked(64)?;
        if sha256(body).as_bytes() != checksum {
            return None;
        }
        let (sha, hashes): (String, Vec<String>) = serde_json::from_slice(body).ok()?;
        let file = self.get(space, &sha)?;
        (file.spans().len() == hashes.len()).then_some((file, hashes))
    }

    fn remember(&self, space: &str, path: &str, sha: &str, hashes: &[String]) {
        if let Ok(body) = serde_json::to_vec(&(sha, hashes)) {
            let mut bytes = sha256(&body).into_bytes();
            bytes.extend(body);
            self.store
                .write(&sha256(path.as_bytes()), &format!("{space}.rows"), &bytes);
        }
    }

    fn get(&self, space: &str, sha: &str) -> Option<FileVectors> {
        codec::decode(&self.store.read(sha, &suffix(space))?)
    }

    fn put(&self, space: &str, sha: &str, vectors: &FileVectors) {
        if let Some(bytes) = codec::encode(vectors) {
            self.store.write(sha, &suffix(space), &bytes);
        }
    }
}
