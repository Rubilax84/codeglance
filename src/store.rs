//! Files kept by the git blob id of the content they were made from, the
//! way the outline, region, word and vector caches keep theirs: an entry is
//! never stale, a changed file simply has another id. Each store is a
//! folder of one root's own among the caches (`CacheDir`), outside every
//! repository.

use crate::atomic;
use crate::cache_dir::CacheDir;
use crate::sessions::session_dir::create_private_dir;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

pub const PRUNE_DAYS: u64 = 30;
pub const PRUNE_AGE: Duration = Duration::from_secs(PRUNE_DAYS * 24 * 60 * 60);
/// An entry read is moved on in time at most this often: often enough for
/// `prune` to keep what is read, rarely enough to cost no write a hit.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// `<cache>/<folder>/<sha[0..2]>/<sha>.<suffix>`.
pub struct BlobStore {
    cache: CacheDir,
    dir: Option<PathBuf>,
    /// Set once the root was marked in use by this process (`CacheDir::mark`).
    marked: OnceLock<()>,
}

impl BlobStore {
    pub fn new(cache: &CacheDir, folder: &str) -> BlobStore {
        BlobStore {
            cache: cache.clone(),
            dir: cache.folder(folder),
            marked: OnceLock::new(),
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
        self.mark();
        Some(bytes)
    }

    /// Best effort and atomic: a temp file renamed over the entry, so a
    /// reader never sees half of one.
    pub fn write(&self, sha: &str, suffix: &str, bytes: &[u8]) {
        let Some(path) = self.entry(sha, suffix) else {
            return;
        };
        let made = path
            .parent()
            .is_some_and(|shard| create_private_dir(shard).is_ok());
        if made && atomic::write_private(&path, bytes).is_ok() {
            self.mark();
        }
    }

    /// Removes the whole folder of another format of the same store, which
    /// nothing reads any more; `folder` is one of the tool's own names.
    pub fn drop_sibling(&self, folder: &str) {
        if let Some(sibling) = self.cache.folder(folder) {
            let _ = fs::remove_dir_all(sibling);
        }
    }

    /// Removes entries (and abandoned temp files) neither written nor read
    /// for `age`; returns how many went.
    pub fn prune(&self, age: Duration) -> usize {
        let Some(cutoff) = SystemTime::now().checked_sub(age) else {
            return 0;
        };
        let Some(Ok(shards)) = self.dir.as_ref().map(fs::read_dir) else {
            return 0;
        };
        let mut removed = 0;
        for shard in shards.flatten().filter(is_dir_entry) {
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

    /// The root marked in use once a process, on its first hit or write.
    fn mark(&self) {
        self.marked.get_or_init(|| self.cache.mark());
    }

    /// `None` for anything but a hex blob id and a plain suffix, so no
    /// input can name a path outside the store, and where nothing is kept.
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
        let dir = self.dir.as_ref()?;
        (hex && plain).then(|| dir.join(&sha[..2]).join(format!("{sha}.{suffix}")))
    }
}

fn is_dir_entry(entry: &fs::DirEntry) -> bool {
    entry.file_type().is_ok_and(|kind| kind.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache_dir::ROOT_FILE;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    const FOLDER: &str = "v9";
    const SUFFIX: &str = "json";

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// A store of a root in `dir`, its caches beside it.
    fn store(dir: &Path) -> (CacheDir, BlobStore) {
        let cache = CacheDir::under(&dir.join("caches"), &dir.join("repo"));
        let store = BlobStore::new(&cache, FOLDER);
        (cache, store)
    }

    #[test]
    fn an_entry_is_written_privately_read_and_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let (cache, store) = store(dir.path());
        store.write(SHA, SUFFIX, b"kept");
        assert_eq!(store.read(SHA, SUFFIX).as_deref(), Some(&b"kept"[..]));
        let shard = cache.folder(FOLDER).unwrap().join(&SHA[..2]);
        let entry = shard.join(format!("{SHA}.{SUFFIX}"));
        assert_eq!((mode(&shard), mode(&entry)), (0o700, 0o600));
        assert!(
            cache.path().unwrap().join(ROOT_FILE).exists(),
            "marked in use"
        );
        assert_eq!(store.prune(Duration::ZERO), 1);
        assert_eq!(store.read(SHA, SUFFIX), None);
    }

    #[test]
    fn an_older_format_s_folder_is_dropped_and_the_store_s_own_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (cache, store) = store(dir.path());
        store.write(SHA, SUFFIX, b"kept");
        fs::create_dir_all(cache.folder("v1").unwrap().join("ab")).unwrap();
        store.drop_sibling("v1");
        assert!(!cache.folder("v1").unwrap().exists());
        assert_eq!(store.read(SHA, SUFFIX).as_deref(), Some(&b"kept"[..]));
    }

    /// Without a home directory there is no folder: nothing is read,
    /// written or pruned, and nothing fails.
    #[test]
    fn where_nothing_is_kept_every_call_is_a_miss() {
        let nowhere = BlobStore::new(&CacheDir::nowhere(), FOLDER);
        nowhere.write(SHA, SUFFIX, b"x");
        assert_eq!(nowhere.read(SHA, SUFFIX), None);
        assert_eq!(nowhere.prune(Duration::ZERO), 0);
        nowhere.drop_sibling("v1");
    }
}
