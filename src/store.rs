//! Files kept by the git blob id of the content they were made from, the
//! way both the outline cache and the vector cache keep theirs: an entry is
//! never stale, a changed file simply has another id.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// The folder any agent tool may keep its cache in, inside the repository.
pub const CACHE_DIR: &str = ".agent-cache";
pub const TOOL_DIR: &str = "codeglance";
pub const PRUNE_DAYS: u64 = 30;
pub const PRUNE_AGE: Duration = Duration::from_secs(PRUNE_DAYS * 24 * 60 * 60);
/// An entry read is moved on in time at most this often: often enough for
/// `prune` to keep what is read, rarely enough to cost no write a hit.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const IGNORE_FILE: &str = ".gitignore";
const IGNORE_EVERYTHING: &str = "*\n";

/// `<root>/.agent-cache/codeglance/<folder>/<sha[0..2]>/<sha>.<suffix>`.
pub struct BlobStore {
    base: PathBuf,
    dir: PathBuf,
    ignored: OnceLock<()>,
}

impl BlobStore {
    pub fn new(root: &Path, folder: &str) -> BlobStore {
        let base = root.join(CACHE_DIR);
        let dir = base.join(TOOL_DIR).join(folder);
        BlobStore {
            base,
            dir,
            ignored: OnceLock::new(),
        }
    }

    /// The entry, its time moved on when it is a day old, so an entry that
    /// is read - an unchanged file's vectors, which a model made - is not
    /// pruned as one nobody wants.
    pub fn read(&self, sha: &str, suffix: &str) -> Option<Vec<u8>> {
        let mut file = File::open(self.entry(sha, suffix)?).ok()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        let now = SystemTime::now();
        let stale = file
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| now.duration_since(modified).unwrap_or_default() >= KEPT_FOR);
        if stale {
            let _ = file.set_modified(now);
        }
        Some(bytes)
    }

    /// Best effort and atomic: a temp file renamed over the entry, so a
    /// reader never sees half of one.
    pub fn write(&self, sha: &str, suffix: &str, bytes: &[u8]) {
        let Some(path) = self.entry(sha, suffix) else {
            return;
        };
        self.ensure_ignored();
        let Some(shard) = path.parent() else {
            return;
        };
        if fs::create_dir_all(shard).is_err() {
            return;
        }
        let _ = crate::atomic::write(&path, bytes);
    }

    /// Removes the whole folder of another format of the same store, which
    /// nothing reads any more; `folder` is one of the tool's own names.
    pub fn drop_sibling(&self, folder: &str) {
        let _ = fs::remove_dir_all(self.base.join(TOOL_DIR).join(folder));
    }

    /// Removes entries (and abandoned temp files) neither written nor read
    /// for `age`; returns how many went.
    pub fn prune(&self, age: Duration) -> usize {
        let Some(cutoff) = SystemTime::now().checked_sub(age) else {
            return 0;
        };
        let Ok(shards) = fs::read_dir(&self.dir) else {
            return 0;
        };
        let mut removed = 0;
        for shard in shards.flatten() {
            let Ok(entries) = fs::read_dir(shard.path()) else {
                continue;
            };
            for entry in entries.flatten() {
                let old = entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .is_ok_and(|modified| modified < cutoff);
                if old && fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        removed
    }

    /// `None` for anything but a hex blob id and a plain suffix, so no
    /// input can name a path outside the store.
    fn entry(&self, sha: &str, suffix: &str) -> Option<PathBuf> {
        let hex = matches!(sha.len(), 40 | 64)
            && sha
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let plain = !suffix.is_empty()
            && !suffix.starts_with('.')
            && suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_');
        (hex && plain).then(|| self.dir.join(&sha[..2]).join(format!("{sha}.{suffix}")))
    }

    /// The `.gitignore` that keeps the cache out of every commit, written
    /// once and never over one that is there.
    fn ensure_ignored(&self) {
        self.ignored.get_or_init(|| {
            if fs::create_dir_all(&self.base).is_ok() {
                let file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(self.base.join(IGNORE_FILE));
                if let Ok(mut file) = file {
                    let _ = file.write_all(IGNORE_EVERYTHING.as_bytes());
                }
            }
        });
    }
}
