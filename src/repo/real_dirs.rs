//! Whether a path git lists is reached without leaving the root. Git does
//! not look past a symlinked folder, but an index entry it was told not to
//! watch (assume-unchanged, skip-worktree) still names a path through one,
//! and reading that path would read whatever the symlink points at.

use super::RepoPath;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// The folders of one root looked at so far, each a real directory or not:
/// a scan asks about many files in the same few folders.
pub struct RealDirs<'a> {
    root: &'a Path,
    seen: HashMap<String, bool>,
}

impl<'a> RealDirs<'a> {
    pub fn new(root: &'a Path) -> Self {
        RealDirs {
            root,
            seen: HashMap::new(),
        }
    }

    /// Whether `path`, relative to the root, is a regular file every folder
    /// of which, down from the root, is a real directory.
    pub fn holds_file(&mut self, path: &RepoPath) -> bool {
        let folders_real = match path.folder() {
            Some(dir) => self.is_real(dir),
            None => true,
        };
        folders_real && is_regular_file(&path.under(self.root))
    }

    /// `dir` and each folder above it, shortest first, real directories.
    fn is_real(&mut self, dir: &str) -> bool {
        let ends = dir
            .match_indices('/')
            .map(|(end, _)| end)
            .chain([dir.len()]);
        for end in ends {
            let folder = &dir[..end];
            let real = match self.seen.get(folder) {
                Some(real) => *real,
                None => {
                    let real = fs::symlink_metadata(self.root.join(folder))
                        .is_ok_and(|meta| meta.is_dir());
                    self.seen.insert(folder.to_owned(), real);
                    real
                }
            };
            if !real {
                return false;
            }
        }
        true
    }
}

/// A symlink is never followed: it could point outside the root.
pub(super) fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn held(dirs: &mut RealDirs, path: &str) -> bool {
        dirs.holds_file(&RepoPath::new(path.to_owned()).unwrap())
    }

    struct Place {
        _dir: tempfile::TempDir,
        root: std::path::PathBuf,
    }

    /// `root/a/b/file.rs` and `root/top.rs`, real, and `outside/id.rs`
    /// beside the root.
    fn place() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/file.rs"), "fn a() {}").unwrap();
        fs::write(root.join("top.rs"), "fn t() {}").unwrap();
        fs::create_dir_all(dir.path().join("outside/deeper")).unwrap();
        fs::write(dir.path().join("outside/id.rs"), "secret").unwrap();
        fs::write(dir.path().join("outside/deeper/id.rs"), "secret").unwrap();
        Place { _dir: dir, root }
    }

    #[test]
    fn a_file_in_real_folders_or_at_the_top_is_held() {
        let place = place();
        let mut dirs = RealDirs::new(&place.root);
        assert!(held(&mut dirs, "a/b/file.rs"));
        assert!(held(&mut dirs, "top.rs"));
        assert!(!held(&mut dirs, "a/b/gone.rs"), "missing");
        assert!(!held(&mut dirs, "a/b"), "a folder is no file");
    }

    #[test]
    fn a_file_past_a_symlinked_folder_at_any_depth_is_not_held() {
        let place = place();
        let outside = place.root.parent().unwrap().join("outside");
        symlink(&outside, place.root.join("x")).unwrap();
        symlink(&outside, place.root.join("a/y")).unwrap();
        let mut dirs = RealDirs::new(&place.root);
        assert!(
            !held(&mut dirs, "x/id.rs"),
            "the folder right under the root"
        );
        assert!(
            !held(&mut dirs, "x/deeper/id.rs"),
            "a folder above the parent"
        );
        assert!(!held(&mut dirs, "a/y/id.rs"), "a folder further down");
        assert!(held(&mut dirs, "a/b/file.rs"), "its sibling still is");
    }

    #[test]
    fn a_symlinked_file_is_not_held() {
        let place = place();
        let outside = place.root.parent().unwrap().join("outside/id.rs");
        symlink(&outside, place.root.join("a/link.rs")).unwrap();
        assert!(!held(&mut RealDirs::new(&place.root), "a/link.rs"));
    }

    /// The answer about a folder is kept: one look per folder per scan.
    #[test]
    fn a_folder_is_looked_at_once() {
        let place = place();
        let mut dirs = RealDirs::new(&place.root);
        assert!(held(&mut dirs, "a/b/file.rs"));
        fs::rename(place.root.join("a/b"), place.root.join("a/c")).unwrap();
        symlink(place.root.join("a/c"), place.root.join("a/b")).unwrap();
        assert!(held(&mut dirs, "a/b/file.rs"), "the first answer is kept");
        assert!(!held(&mut RealDirs::new(&place.root), "a/b/file.rs"));
    }
}
