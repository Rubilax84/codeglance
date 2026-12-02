//! Outlines kept by the blob id of the content they were read from: an
//! entry can never be stale, a changed file simply has another id.

use crate::outline::Outline;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// The folder any agent tool may keep its cache in, inside the repository.
pub const CACHE_DIR: &str = ".agent-cache";
pub const TOOL_DIR: &str = "codeglance";
/// Raised whenever what an outline holds changes shape or meaning.
pub const FORMAT_VERSION: &str = "v1";
pub const PRUNE_DAYS: u64 = 30;
pub const PRUNE_AGE: Duration = Duration::from_secs(PRUNE_DAYS * 24 * 60 * 60);
const IGNORE_FILE: &str = ".gitignore";
const IGNORE_EVERYTHING: &str = "*\n";
const ENTRY_EXTENSION: &str = "json";
const TEMP_EXTENSION: &str = "tmp";

pub trait OutlineCache: Send + Sync {
    fn get(&self, sha: &str) -> Option<Outline>;
    /// Best effort: a cache that cannot be written only costs a re-parse.
    fn put(&self, sha: &str, outline: &Outline);
}

/// `<root>/.agent-cache/codeglance/v1/<sha[0..2]>/<sha>.json`.
pub struct FileCache {
    base: PathBuf,
    dir: PathBuf,
    ignored: OnceLock<()>,
}

impl FileCache {
    pub fn new(root: &Path) -> FileCache {
        let base = root.join(CACHE_DIR);
        let dir = base.join(TOOL_DIR).join(FORMAT_VERSION);
        FileCache {
            base,
            dir,
            ignored: OnceLock::new(),
        }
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

    fn entry(&self, sha: &str) -> Option<PathBuf> {
        let valid = matches!(sha.len(), 40 | 64)
            && sha
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        valid.then(|| {
            self.dir
                .join(&sha[..2])
                .join(format!("{sha}.{ENTRY_EXTENSION}"))
        })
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

impl OutlineCache for FileCache {
    fn get(&self, sha: &str) -> Option<Outline> {
        let bytes = fs::read(self.entry(sha)?).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn put(&self, sha: &str, outline: &Outline) {
        let Some(path) = self.entry(sha) else {
            return;
        };
        let Ok(json) = serde_json::to_vec(outline) else {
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
        if fs::write(&temp, json).is_ok() && fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&temp);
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
