//! Files kept by the git blob id of the content they were made from, the
//! way both the outline cache and the vector cache keep theirs: an entry is
//! never stale, a changed file simply has another id.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// The folder any agent tool may keep its cache in, inside the repository.
pub const CACHE_DIR: &str = ".agent-cache";
pub const TOOL_DIR: &str = "codeglance";
pub const PRUNE_DAYS: u64 = 30;
pub const PRUNE_AGE: Duration = Duration::from_secs(PRUNE_DAYS * 24 * 60 * 60);
const IGNORE_FILE: &str = ".gitignore";
const IGNORE_EVERYTHING: &str = "*\n";
const TEMP_EXTENSION: &str = "tmp";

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

    pub fn read(&self, sha: &str, suffix: &str) -> Option<Vec<u8>> {
        fs::read(self.entry(sha, suffix)?).ok()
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
        let temp = path.with_extension(format!("{}.{TEMP_EXTENSION}", std::process::id()));
        if fs::write(&temp, bytes).is_ok() && fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&temp);
        }
    }

    /// Removes the whole folder of another format of the same store, which
    /// nothing reads any more; `folder` is one of the tool's own names.
    pub fn drop_sibling(&self, folder: &str) {
        let _ = fs::remove_dir_all(self.base.join(TOOL_DIR).join(folder));
    }

    /// Removes entries (and abandoned temp files) not written for `age`;
    /// returns how many went.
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
