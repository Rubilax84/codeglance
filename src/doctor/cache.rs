//! Whether the root's caches can be kept: its folder under
//! `~/.cache/codeglance/repos` (`cache_dir`) writable, or the nearest
//! folder above it that is there, and whether the outlines and vectors
//! are cached already or are made on the first call.

use super::shown_path::shown_path;
use super::{Check, Probe};
use crate::cache::FORMAT_VERSION;
use crate::cache_dir::{CACHES_DIR, CacheDir};
use crate::repo::{Root, main_checkout};
use crate::vectors::VECTORS_FOLDER;
use rustix::fs::{Access, access};
use std::path::{Path, PathBuf};

const NAME: &str = "cache";

pub struct CacheProbe {
    root: Option<Root>,
    home: Option<PathBuf>,
}

impl CacheProbe {
    pub fn new(root: Option<Root>, home: Option<PathBuf>) -> CacheProbe {
        CacheProbe { root, home }
    }
}

impl Probe for CacheProbe {
    fn check(&self) -> Check {
        let Some(home) = &self.home else {
            return Check::fail(
                NAME,
                "HOME is not an absolute path: nothing is cached, every call reads again",
                "set HOME to your home directory",
            );
        };
        let Some(root) = &self.root else {
            return Check::warn(
                NAME,
                "no repository here: nothing to cache",
                "see repository",
            );
        };
        let caches = home.join(CACHES_DIR);
        let own = CacheDir::under(&caches, root.dir());
        let dir = own.path().expect("a folder under a home");
        let shown = |path: &Path| shown_path(path, Some(home));
        let (nearest, writable) = nearest_writable(dir);
        if !writable {
            return Check::fail(
                NAME,
                format!("{} cannot be written: nothing is cached", shown(&nearest)),
                format!("make {} a folder you can write to", shown(&nearest)),
            );
        }
        let shared = match root {
            Root::Repository(top) => CacheDir::under(&caches, &main_checkout(top)),
            Root::Folder(_) => own.clone(),
        };
        let outlines = state("outlines", own.folder(FORMAT_VERSION));
        let vectors = state("vectors", shared.folder(VECTORS_FOLDER));
        Check::ok(NAME, format!("{}: {outlines}, {vectors}", shown(dir)))
    }
}

/// The nearest of `dir` and the folders above it that is there, and
/// whether this user may make files in it.
fn nearest_writable(dir: &Path) -> (PathBuf, bool) {
    let nearest = dir.ancestors().find(|at| at.exists()).unwrap_or(dir);
    let writable = nearest.is_dir() && access(nearest, Access::WRITE_OK | Access::EXEC_OK).is_ok();
    (nearest.to_path_buf(), writable)
}

/// `what` cached, or made on the first call that needs it.
fn state(what: &str, folder: Option<PathBuf>) -> String {
    match folder.is_some_and(|folder| folder.is_dir()) {
        true => format!("{what} cached"),
        false => format!("{what} made on first call"),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::doctor::State;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn probe(root: &Path, home: &Path) -> Check {
        let root = Root::Repository(root.to_path_buf());
        CacheProbe::new(Some(root), Some(home.to_path_buf())).check()
    }

    #[test]
    fn a_fresh_home_is_writable_and_everything_is_made_on_first_call() {
        let (home, repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let check = probe(repo.path(), home.path());
        assert_eq!(check.state, State::Ok, "{check:?}");
        assert!(
            check.detail.starts_with("~/.cache/codeglance/repos/"),
            "{}",
            check.detail
        );
        assert!(
            check
                .detail
                .ends_with("outlines made on first call, vectors made on first call"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn what_is_cached_already_is_said() {
        let (home, repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let own = CacheDir::under(&home.path().join(CACHES_DIR), repo.path());
        fs::create_dir_all(own.folder(FORMAT_VERSION).unwrap()).unwrap();
        fs::create_dir_all(own.folder(VECTORS_FOLDER).unwrap()).unwrap();
        let check = probe(repo.path(), home.path());
        assert!(
            check.detail.ends_with("outlines cached, vectors cached"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_cache_folder_that_cannot_be_written_is_a_failure() {
        let (home, repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let cache = home.path().join(".cache");
        fs::create_dir_all(&cache).unwrap();
        fs::set_permissions(&cache, fs::Permissions::from_mode(0o500)).unwrap();
        let check = probe(repo.path(), home.path());
        fs::set_permissions(&cache, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(check.state, State::Fail, "{check:?}");
        assert!(
            check.detail.starts_with("~/.cache cannot be written"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_file_where_the_cache_folder_goes_is_a_failure() {
        let (home, repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let file = home.path().join(".cache");
        fs::write(&file, "").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            probe(repo.path(), home.path()).state,
            State::Fail,
            "even runnable"
        );
    }

    #[test]
    fn a_folder_of_repositories_keeps_its_vectors_in_its_own_folder() {
        let (home, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(dir.path().join("api/.git")).unwrap();
        let folder = crate::repo::Folder::at(dir.path()).expect("a folder of repositories");
        let own = CacheDir::under(&home.path().join(CACHES_DIR), dir.path());
        fs::create_dir_all(own.folder(VECTORS_FOLDER).unwrap()).unwrap();
        let root = Some(Root::Folder(folder));
        let check = CacheProbe::new(root, Some(home.path().to_path_buf())).check();
        assert!(check.detail.ends_with("vectors cached"), "{}", check.detail);
    }

    #[test]
    fn without_a_home_or_a_repository_nothing_is_cached() {
        let repo = tempfile::tempdir().unwrap();
        let root = Some(Root::Repository(repo.path().to_path_buf()));
        assert_eq!(CacheProbe::new(root, None).check().state, State::Fail);
        let home = Some(repo.path().to_path_buf());
        assert_eq!(CacheProbe::new(None, home).check().state, State::Warn);
    }
}
