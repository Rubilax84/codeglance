//! Files kept by the git blob id of the content they were made from, the
//! way both the outline cache and the vector cache keep theirs: an entry is
//! never stale, a changed file simply has another id.
//!
//! A repository may commit a symlink anywhere on the way to an entry -
//! `.agent-cache`, the tool's folder, a format's folder, a shard, an entry -
//! and following one would read forged entries from, write into and prune
//! a folder outside the repository. So each of them has to be what it is
//! made as, a real directory or a regular file, or the store is left alone.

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
    tool: PathBuf,
    dir: PathBuf,
    ignored: OnceLock<()>,
    /// Set once `base`, `tool` and `dir` were seen to be real directories:
    /// every read after asks only about its shard and its entry.
    real: OnceLock<()>,
}

impl BlobStore {
    pub fn new(root: &Path, folder: &str) -> BlobStore {
        let base = root.join(CACHE_DIR);
        let tool = base.join(TOOL_DIR);
        let dir = tool.join(folder);
        BlobStore {
            base,
            tool,
            dir,
            ignored: OnceLock::new(),
            real: OnceLock::new(),
        }
    }

    /// The entry, its time moved on when it is a day old, so an entry that
    /// is read - an unchanged file's vectors, which a model made - is not
    /// pruned as one nobody wants.
    pub fn read(&self, sha: &str, suffix: &str) -> Option<Vec<u8>> {
        let entry = self.entry(sha, suffix)?;
        let in_place = self.is_real()
            && entry.parent().is_some_and(is_real_dir)
            && fs::symlink_metadata(&entry).is_ok_and(|meta| meta.is_file());
        if !in_place {
            return None;
        }
        let mut file = File::open(entry).ok()?;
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
        let Some(shard) = path.parent() else {
            return;
        };
        let makeable = [&self.base, &self.tool, &self.dir, shard]
            .into_iter()
            .all(is_real_dir_or_absent);
        if !makeable {
            return;
        }
        self.ensure_ignored();
        if fs::create_dir_all(shard).is_err() {
            return;
        }
        let _ = crate::atomic::write(&path, bytes);
    }

    /// Removes the whole folder of another format of the same store, which
    /// nothing reads any more; `folder` is one of the tool's own names. A
    /// symlink there is a file the repository holds, not such a folder.
    pub fn drop_sibling(&self, folder: &str) {
        let sibling = self.tool.join(folder);
        if is_real_dir(&self.base) && is_real_dir(&self.tool) && is_real_dir(&sibling) {
            let _ = fs::remove_dir_all(sibling);
        }
    }

    /// Removes entries (and abandoned temp files) neither written nor read
    /// for `age`; returns how many went.
    pub fn prune(&self, age: Duration) -> usize {
        let Some(cutoff) = SystemTime::now().checked_sub(age) else {
            return 0;
        };
        if !self.is_real() {
            return 0;
        }
        let Ok(shards) = fs::read_dir(&self.dir) else {
            return 0;
        };
        let mut removed = 0;
        // `file_type` of a directory entry is the entry's own: a symlink is
        // neither a directory gone into nor a file removed.
        for shard in shards.flatten().filter(is_dir_entry) {
            let Ok(entries) = fs::read_dir(shard.path()) else {
                continue;
            };
            for entry in entries.flatten().filter(is_file_entry) {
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

    /// Whether the folders down to `dir` are all real directories.
    fn is_real(&self) -> bool {
        if self.real.get().is_some() {
            return true;
        }
        let real = [&self.base, &self.tool, &self.dir]
            .map(PathBuf::as_path)
            .into_iter()
            .all(is_real_dir);
        if real {
            let _ = self.real.set(());
        }
        real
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

/// A directory itself, not a symlink to one.
fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// What `write` may make or go into: a real directory, or nothing yet.
fn is_real_dir_or_absent(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => meta.is_dir(),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

fn is_dir_entry(entry: &fs::DirEntry) -> bool {
    entry.file_type().is_ok_and(|kind| kind.is_dir())
}

fn is_file_entry(entry: &fs::DirEntry) -> bool {
    entry.file_type().is_ok_and(|kind| kind.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    const FOLDER: &str = "v9";
    const SUFFIX: &str = "json";
    const FORGED: &[u8] = b"forged";
    /// Older than `PRUNE_AGE`, so prune would take it.
    const LONG_AGO: Duration = Duration::from_secs(PRUNE_DAYS * 2 * 24 * 60 * 60);

    /// A repository root and a folder beside it that is not the repository's.
    struct Place {
        _dir: tempfile::TempDir,
        root: PathBuf,
        outside: PathBuf,
    }

    impl Place {
        fn new() -> Place {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("repo");
            let outside = dir.path().join("outside");
            fs::create_dir_all(&root).unwrap();
            fs::create_dir_all(&outside).unwrap();
            Place {
                _dir: dir,
                root,
                outside,
            }
        }

        fn store(&self) -> BlobStore {
            BlobStore::new(&self.root, FOLDER)
        }

        /// The folders from the root down to the store's, in order.
        fn chain(&self) -> [PathBuf; 3] {
            let base = self.root.join(CACHE_DIR);
            let tool = base.join(TOOL_DIR);
            let dir = tool.join(FOLDER);
            [base, tool, dir]
        }

        /// A file at `relative` outside, old enough to prune.
        fn old_file(&self, relative: &str, bytes: &[u8]) -> PathBuf {
            let path = self.outside.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            let then = SystemTime::now() - LONG_AGO;
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(then)
                .unwrap();
            path
        }

        /// Every file outside, sorted.
        fn outside_files(&self) -> Vec<PathBuf> {
            fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
                for entry in fs::read_dir(dir).unwrap().flatten() {
                    match entry.file_type().unwrap().is_dir() {
                        true => walk(&entry.path(), out),
                        false => out.push(entry.path()),
                    }
                }
            }
            let mut files = Vec::new();
            walk(&self.outside, &mut files);
            files.sort();
            files
        }
    }

    fn shard_entry() -> String {
        format!("{}/{SHA}.{SUFFIX}", &SHA[..2])
    }

    #[test]
    fn a_real_store_is_written_read_and_pruned() {
        let place = Place::new();
        let store = place.store();
        store.write(SHA, SUFFIX, b"kept");
        assert_eq!(store.read(SHA, SUFFIX).as_deref(), Some(&b"kept"[..]));
        assert_eq!(store.prune(Duration::ZERO), 1);
        assert_eq!(store.read(SHA, SUFFIX), None);
    }

    /// Each folder on the way, a symlink out of the repository: the store
    /// reads nothing through it, writes nothing and prunes nothing there.
    #[test]
    fn a_symlink_on_the_way_to_the_store_is_never_followed() {
        for (link, inside) in [
            (0, format!("{TOOL_DIR}/{FOLDER}/{}", shard_entry())),
            (1, format!("{FOLDER}/{}", shard_entry())),
            (2, shard_entry()),
        ] {
            let place = Place::new();
            let planted = place.old_file(&inside, FORGED);
            let chain = place.chain();
            fs::create_dir_all(chain[link].parent().unwrap()).unwrap();
            symlink(&place.outside, &chain[link]).unwrap();
            let store = place.store();
            assert_eq!(store.read(SHA, SUFFIX), None, "link {link}: read through");
            assert_eq!(store.prune(PRUNE_AGE), 0, "link {link}: pruned through");
            store.write(SHA, "other", b"written");
            assert_eq!(
                place.outside_files(),
                std::slice::from_ref(&planted),
                "link {link}"
            );
            assert_eq!(fs::read(&planted).unwrap(), FORGED, "link {link}");
        }
    }

    #[test]
    fn a_symlinked_shard_or_entry_is_neither_read_nor_pruned() {
        let place = Place::new();
        let store = place.store();
        store.write(SHA, SUFFIX, b"real");
        let [_, _, dir] = place.chain();
        let shard = dir.join(&SHA[..2]);
        // The entry itself a symlink to a file outside.
        let target = place.old_file("entry.json", FORGED);
        let entry = shard.join(format!("{SHA}.{SUFFIX}"));
        fs::remove_file(&entry).unwrap();
        symlink(&target, &entry).unwrap();
        assert_eq!(store.read(SHA, SUFFIX), None, "entry followed");
        assert_eq!(store.prune(Duration::ZERO), 0, "a symlink is no entry");
        assert!(fs::symlink_metadata(&entry).is_ok());
        // The shard a symlink to a folder outside.
        fs::remove_dir_all(&shard).unwrap();
        let planted = place.old_file(&format!("shard/{SHA}.{SUFFIX}"), FORGED);
        symlink(planted.parent().unwrap(), &shard).unwrap();
        assert_eq!(store.read(SHA, SUFFIX), None, "shard followed");
        assert_eq!(store.prune(Duration::ZERO), 0, "shard gone into");
        store.write(SHA, SUFFIX, b"written");
        assert_eq!(fs::read(&planted).unwrap(), FORGED);
        assert_eq!(place.outside_files().len(), 2, "nothing written outside");
    }

    #[test]
    fn an_older_format_is_dropped_only_when_it_is_a_real_folder() {
        let place = Place::new();
        let store = place.store();
        store.write(SHA, SUFFIX, b"real");
        let [_, tool, _] = place.chain();
        fs::create_dir_all(tool.join("v1/ab")).unwrap();
        store.drop_sibling("v1");
        assert!(!tool.join("v1").exists(), "a real older folder goes");
        let kept = place.old_file("v2/handler.ts", b"theirs");
        symlink(kept.parent().unwrap(), tool.join("v2")).unwrap();
        store.drop_sibling("v2");
        assert!(kept.exists());
        assert!(
            fs::symlink_metadata(tool.join("v2")).is_ok(),
            "the link stays"
        );
    }

    #[test]
    fn a_symlinked_tool_folder_keeps_its_older_formats_out_of_reach() {
        let place = Place::new();
        let kept = place.old_file("api/v1/handler.ts", b"theirs");
        let [base, tool, _] = place.chain();
        fs::create_dir_all(&base).unwrap();
        symlink(place.outside.join("api"), &tool).unwrap();
        place.store().drop_sibling("v1");
        assert!(kept.exists());
    }
}
