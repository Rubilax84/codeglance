//! One file outside every repository, read as a repository of that file
//! alone: it is the only path listed and the only one read, so nothing
//! beside it (an ignored secret, a folder's other files) is ever touched.

use super::real_dirs::is_regular_file;
use super::{Blob, Repo, RepoSource};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct LoneFile {
    dir: PathBuf,
    name: String,
}

impl LoneFile {
    /// `None` unless `path` is a regular file: a folder, a symlink or
    /// nothing at all is not read.
    pub fn at(path: &Path) -> Option<LoneFile> {
        if !is_regular_file(path) {
            return None;
        }
        Some(LoneFile {
            dir: path.parent()?.to_path_buf(),
            name: path.file_name()?.to_str()?.to_owned(),
        })
    }

    /// The path the file is asked for by, its name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl RepoSource for LoneFile {
    fn scan(&self) -> Result<Repo> {
        Ok(Repo {
            root: self.dir.clone(),
            files: BTreeMap::from([(self.name.clone(), Blob::Changed)]),
            copies: BTreeSet::new(),
            unread: BTreeSet::new(),
            top_entries: Default::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_regular_file_is_its_only_path_and_anything_else_is_none() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(dir.path().join("secret.env"), "KEY=1\n").unwrap();
        let lone = LoneFile::at(&dir.path().join("a.rs")).unwrap();
        let repo = lone.scan().unwrap();
        let paths: Vec<&str> = repo.files().map(|(path, _)| path).collect();
        assert_eq!(paths, ["a.rs"]);
        assert_eq!(repo.read("a.rs").unwrap(), b"fn a() {}\n");
        assert!(
            repo.read("secret.env").is_err(),
            "nothing beside it is read"
        );
        assert!(LoneFile::at(dir.path()).is_none(), "a folder");
        assert!(LoneFile::at(&dir.path().join("missing.rs")).is_none());
        std::os::unix::fs::symlink(dir.path().join("a.rs"), dir.path().join("b.rs")).unwrap();
        assert!(
            LoneFile::at(&dir.path().join("b.rs")).is_none(),
            "a symlink"
        );
    }
}
