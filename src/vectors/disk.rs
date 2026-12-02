//! Vectors on disk beside the outlines, one file per blob and space.

use super::{FileVectors, VectorCache, codec};
use crate::store::BlobStore;
use std::path::Path;
use std::time::Duration;

/// Raised whenever the entry format changes.
pub const VECTORS_FOLDER: &str = "vectors-v1";
const ENTRY_EXTENSION: &str = "vec";

/// `<root>/.agent-cache/codeglance/vectors-v1/<sha[0..2]>/<sha>.<space>.vec`.
pub struct DiskVectors {
    store: BlobStore,
}

impl DiskVectors {
    pub fn new(root: &Path) -> DiskVectors {
        DiskVectors {
            store: BlobStore::new(root, VECTORS_FOLDER),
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
    fn get(&self, space: &str, sha: &str) -> Option<FileVectors> {
        codec::decode(&self.store.read(sha, &suffix(space))?)
    }

    fn put(&self, space: &str, sha: &str, vectors: &FileVectors) {
        if let Some(bytes) = codec::encode(vectors) {
            self.store.write(sha, &suffix(space), &bytes);
        }
    }
}
