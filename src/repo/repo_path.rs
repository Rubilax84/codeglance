//! A path git gave, checked once to name a file inside the root. Git
//! itself refuses `..`, an absolute path or `.git` when it adds a file, but
//! it reads an index as it finds it, and a repository downloaded with a
//! hand-written one lists `../outside/a.ts` or `/etc/hosts` as tracked.
//! The only way to the disk for a listed file takes this type, so a path
//! that was never checked cannot reach it.

use std::borrow::Borrow;
use std::path::{Component, Path, PathBuf};

/// The folder git keeps a repository in, refused in any letter case: a
/// case-insensitive disk opens `.GIT/config` as `.git/config`.
const GIT_DIR: &str = ".git";

/// A path relative to the root made only of plain names: no `..`, no `.`,
/// no empty part, nothing absolute and no `.git` anywhere.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RepoPath(String);

impl RepoPath {
    /// `path` when it names a file inside the root; otherwise it is given
    /// back, to be set aside.
    pub fn new(path: String) -> Result<RepoPath, String> {
        match path.split('/').all(is_plain_part) {
            true => Ok(RepoPath(path)),
            false => Err(path),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The folder it is in, relative to the root; `None` at the top.
    pub fn folder(&self) -> Option<&str> {
        self.0.rsplit_once('/').map(|(folder, _)| folder)
    }

    /// Where it is on disk under `root`: never outside it, as every part
    /// is a plain name.
    pub fn under(&self, root: &Path) -> PathBuf {
        root.join(&self.0)
    }
}

impl Borrow<str> for RepoPath {
    fn borrow(&self) -> &str {
        &self.0
    }
}

/// One part of a path between slashes: a single name, as the platform
/// reads it, that neither climbs, stays, starts at a root or a drive nor
/// opens the git folder.
fn is_plain_part(part: &str) -> bool {
    let mut components = Path::new(part).components();
    let single = matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(name)), None) if name == part
    );
    single && !part.eq_ignore_ascii_case(GIT_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_of_plain_names_is_taken() {
        for path in [
            "a.ts",
            "src/a.ts",
            ".github/x.yml",
            "a/.gitignore",
            "a..b/c",
        ] {
            assert_eq!(RepoPath::new(path.to_owned()).unwrap().as_str(), path);
        }
    }

    #[test]
    fn a_path_that_could_leave_the_root_or_open_git_is_given_back() {
        for path in [
            "",
            "../outside/a.ts",
            "a/../../b.ts",
            "a/./b.ts",
            "./a.ts",
            "a//b.ts",
            "a/",
            "/etc/hosts",
            "/",
            ".git/config",
            ".GIT/config",
            "sub/.Git/HEAD",
            "a/.git",
        ] {
            assert_eq!(RepoPath::new(path.to_owned()), Err(path.to_owned()));
        }
    }

    #[test]
    fn its_folder_and_place_on_disk() {
        let deep = RepoPath::new("a/b/c.rs".to_owned()).unwrap();
        assert_eq!(deep.folder(), Some("a/b"));
        assert_eq!(deep.under(Path::new("/r")), Path::new("/r/a/b/c.rs"));
        assert_eq!(RepoPath::new("c.rs".to_owned()).unwrap().folder(), None);
    }
}
