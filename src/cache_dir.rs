//! Where one root's caches are kept: in the user's own cache folder,
//! `$HOME/.cache/codeglance/repos/<key>`, the key a hash of the root's real
//! path (`path_key`). Never inside a repository, so nothing a repository
//! holds - a committed folder under any spelling, a symlink, a submodule -
//! can be the cache or point at it, and nothing is written into the
//! repository. Readable by its owner only: folders 0700, files 0600.

use crate::atomic;
use crate::hash::path_key;
use crate::home::home;
use crate::sessions::session_dir::{self, create_private_dir};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Where every root's caches are kept, under the home directory.
pub const CACHES_DIR: &str = ".cache/codeglance/repos";
/// Names the root for whoever looks at the folders; its time, moved on
/// while the root is in use, is what `prune_abandoned` goes by.
pub const ROOT_FILE: &str = "root";
/// The root file's time is moved on at most this often.
const FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// Separate from the usage marker: reading a cache must not postpone its cleanup.
const LAST_PRUNE: &str = "last-prune";

/// One root's folder among the caches; none without a home directory, and
/// then nothing is kept.
#[derive(Clone, Debug)]
pub struct CacheDir {
    dir: Option<PathBuf>,
    root: PathBuf,
}

impl CacheDir {
    /// The folder of the root at `root` under `$HOME`.
    pub fn of(root: &Path) -> CacheDir {
        match caches_dir() {
            Some(caches) => CacheDir::under(&caches, root),
            None => CacheDir::nowhere(),
        }
    }

    /// Where nothing is kept: every read misses, every write is dropped.
    pub fn nowhere() -> CacheDir {
        CacheDir {
            dir: None,
            root: PathBuf::new(),
        }
    }

    /// The folder of the root at `root` among `caches`.
    pub fn under(caches: &Path, root: &Path) -> CacheDir {
        CacheDir {
            dir: Some(caches.join(path_key(root))),
            root: root.to_path_buf(),
        }
    }

    /// The root's own folder; `None` where nothing is kept.
    pub fn path(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// The folder `name` of one store inside it.
    pub fn folder(&self, name: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|dir| dir.join(name))
    }

    /// Avoid walking every shard at every MCP launch. Concurrent launches
    /// may both prune. A missing stamp or a clock rollback always retries.
    pub fn prune_daily(&self, prune: impl FnOnce()) {
        let Some(stamp) = self.folder(LAST_PRUNE) else {
            return;
        };
        if fs::symlink_metadata(&stamp).is_ok_and(|meta| {
            meta.is_file()
                && meta
                    .modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age < FRESH_FOR)
        }) {
            return;
        }
        prune();
        // Do not create an empty cache for a project that has never used one.
        if stamp
            .parent()
            .is_some_and(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()))
        {
            let _ = atomic::write_private(&stamp, b"");
        }
    }

    /// Marks the root as in use: its root file written, or its time moved
    /// on once it is `FRESH_FOR` old. Best effort.
    pub fn mark(&self) {
        let Some(dir) = &self.dir else {
            return;
        };
        let file = dir.join(ROOT_FILE);
        let fresh = fs::metadata(&file)
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| SystemTime::now().duration_since(at).unwrap_or_default() < FRESH_FOR);
        if !fresh && create_private_dir(dir).is_ok() {
            let _ = atomic::write_private(&file, self.root.to_string_lossy().as_bytes());
        }
    }
}

/// `$HOME/.cache/codeglance/repos`, or `None` without a home directory.
pub fn caches_dir() -> Option<PathBuf> {
    home().map(|home| home.join(CACHES_DIR))
}

/// Removes the folders of roots not in use for `age` - a repository or a
/// worktree deleted since - whole; returns how many went.
pub fn prune_abandoned(caches: &Path, age: Duration) -> usize {
    session_dir::prune(caches, age)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::os::unix::fs::PermissionsExt;

    const LONG_AGO: Duration = Duration::from_secs(40 * 24 * 60 * 60);

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn age(path: &Path, by: Duration) {
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - by).unwrap();
    }

    #[test]
    fn a_root_s_folder_is_outside_it_and_one_for_every_name_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let caches = dir.path().join("caches");
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        fs::create_dir_all(&one).unwrap();
        fs::create_dir_all(&two).unwrap();
        let of = |root: &Path| CacheDir::under(&caches, root).path().unwrap().to_path_buf();
        assert!(of(&one).starts_with(&caches) && !of(&one).starts_with(&one));
        assert_ne!(of(&one), of(&two));
        assert_eq!(of(&one), of(&dir.path().join("two/../one")));
    }

    #[test]
    fn a_mark_names_the_root_privately_and_is_kept_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        let cache = CacheDir::under(&dir.path().join("caches"), &root);
        let folder = cache.path().unwrap();
        let file = folder.join(ROOT_FILE);
        cache.mark();
        assert_eq!(fs::read_to_string(&file).unwrap(), root.to_string_lossy());
        assert_eq!((mode(folder), mode(&file)), (0o700, 0o600));
        age(&file, FRESH_FOR / 2);
        let young = fs::metadata(&file).unwrap().modified().unwrap();
        cache.mark();
        let kept = fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(kept, young, "a young mark is left alone");
        age(&file, FRESH_FOR * 2);
        cache.mark();
        let moved = fs::metadata(&file).unwrap().modified().unwrap();
        assert!(moved > young, "an old mark is moved on");
    }

    #[test]
    fn daily_pruning_is_independent_of_reads_and_skips_empty_caches() {
        let dir = tempfile::tempdir().unwrap();
        let cache = CacheDir::under(dir.path(), &dir.path().join("repo"));
        cache.prune_daily(|| {});
        assert!(!cache.path().unwrap().exists());
        cache.mark();
        let mut calls = 0;
        cache.prune_daily(|| calls += 1);
        let stamp = cache.folder(LAST_PRUNE).unwrap();
        assert_eq!(mode(&stamp), 0o600);
        cache.prune_daily(|| calls += 1);
        assert_eq!(calls, 1);
        age(&stamp, FRESH_FOR * 2);
        cache.mark();
        cache.prune_daily(|| calls += 1);
        assert_eq!(calls, 2);
    }

    #[test]
    fn nowhere_has_no_folder_and_marks_nothing() {
        let cache = CacheDir::nowhere();
        assert_eq!((cache.path(), cache.folder("v5")), (None, None));
        cache.mark();
    }

    #[test]
    fn only_the_folders_of_roots_unused_for_the_age_are_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let caches = dir.path().join("caches");
        let used = CacheDir::under(&caches, &dir.path().join("used"));
        let gone = CacheDir::under(&caches, &dir.path().join("gone"));
        for cache in [&used, &gone] {
            cache.mark();
        }
        let folder = gone.path().unwrap();
        age(&folder.join(ROOT_FILE), LONG_AGO);
        File::open(folder)
            .unwrap()
            .set_modified(SystemTime::now() - LONG_AGO)
            .unwrap();
        assert_eq!(prune_abandoned(&caches, LONG_AGO / 2), 1);
        assert!(used.path().unwrap().exists() && !folder.exists());
    }
}
