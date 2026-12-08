//! The files git knows in one repository, and the only way to read them.

mod folder;
pub(crate) mod git;
mod guard;
mod lone;
pub(crate) mod neutral_git;
mod source;
mod toplevel;

pub use folder::Folder;
pub use guard::Target;
pub use lone::LoneFile;
pub use source::{NoRepository, ONE_REPOSITORY, RepoSource, Root, SingleRoot};

use crate::hash::blob_sha1;
use anyhow::{Context, Result, bail};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread;

/// How the content of a known file is identified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blob {
    /// Unchanged since the index: git already holds its blob id.
    Indexed(String),
    /// Modified or untracked: it has to be read and hashed from disk.
    Changed,
}

/// A snapshot of the files git tracks plus the untracked ones it does not
/// ignore, taken when the repository is scanned.
#[derive(Debug)]
pub struct Repo {
    root: PathBuf,
    files: BTreeMap<String, Blob>,
    /// Files that are a copy of another of `files`, byte for byte: known
    /// and readable, but listed once, under the other's path.
    copies: BTreeSet<String>,
}

impl Repo {
    /// The top level of the repository that holds `start`.
    pub fn toplevel(start: &Path) -> Result<PathBuf> {
        toplevel::find(start)
    }

    /// The repository that holds `start`, scanned now.
    pub fn discover(start: &Path) -> Result<Repo> {
        Repo::scan(toplevel::find(start)?)
    }

    /// Lists the files of the repository whose top level is `root`: the
    /// index and the working tree are asked at the same time.
    pub fn scan(root: PathBuf) -> Result<Repo> {
        let (entries, changes) = thread::scope(|scope| {
            let changes = scope.spawn(|| git::worktree_changes(&root));
            let entries = git::index_entries(&root);
            let changes = changes.join().unwrap_or_else(|panic| resume_unwind(panic));
            (entries, changes)
        });
        let mut files = BTreeMap::new();
        for entry in entries? {
            let blob = match (entry.stage, entry.unwatched) {
                (0, false) => Blob::Indexed(entry.sha),
                (0, true) if !is_regular_file(&root.join(&entry.path)) => continue,
                _ => Blob::Changed,
            };
            files.insert(entry.path, blob);
        }
        for change in changes? {
            match change {
                git::Change::Deleted(path) => {
                    files.remove(&path);
                }
                git::Change::Modified(path) => {
                    if let Some(blob) = files.get_mut(&path) {
                        *blob = Blob::Changed;
                    }
                }
                git::Change::Untracked(path) => {
                    if is_regular_file(&root.join(&path)) {
                        files.insert(path, Blob::Changed);
                    }
                }
            }
        }
        Ok(Repo {
            root,
            files,
            copies: BTreeSet::new(),
        })
    }

    /// Several repositories under `root` as one, each path prefixed with
    /// the directory its repository is in.
    pub fn nested(root: PathBuf, parts: Vec<(String, Repo)>) -> Repo {
        let files = parts
            .into_iter()
            .flat_map(|(dir, repo)| {
                repo.files
                    .into_iter()
                    .map(move |(path, blob)| (format!("{dir}/{path}"), blob))
            })
            .collect();
        Repo {
            root,
            files,
            copies: BTreeSet::new(),
        }
    }

    /// The same, with `copies` listed only under the paths they copy.
    pub fn with_copies(self, copies: BTreeSet<String>) -> Repo {
        Repo { copies, ..self }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Every known path, sorted.
    pub fn files(&self) -> impl Iterator<Item = (&str, &Blob)> {
        self.files.iter().map(|(path, blob)| (path.as_str(), blob))
    }

    /// Every known path but the copies, sorted: what a search over the
    /// whole repository looks through.
    pub fn distinct(&self) -> impl Iterator<Item = (&str, &Blob)> {
        self.files()
            .filter(|(path, _)| !self.copies.contains(*path))
    }

    /// The known paths inside directory `dir` ("" is the whole repository).
    pub fn files_under<'a>(&'a self, dir: &'a str) -> impl Iterator<Item = (&'a str, &'a Blob)> {
        let prefix = match dir {
            "" => String::new(),
            _ => format!("{dir}/"),
        };
        self.files
            .range(prefix.clone()..)
            .take_while(move |(path, _)| path.starts_with(&prefix))
            .map(|(path, blob)| (path.as_str(), blob))
    }

    pub fn blob(&self, path: &str) -> Option<&Blob> {
        self.files.get(path)
    }

    /// The blob id of a known file's content: the one git holds when it is
    /// unchanged, otherwise hashed from what is on disk now.
    pub fn blob_id(&self, path: &str) -> Result<String> {
        match self.blob(path) {
            Some(Blob::Indexed(sha)) => Ok(sha.clone()),
            Some(Blob::Changed) => Ok(blob_sha1(&self.read(path)?)),
            None => bail!("`{path}` is not a file git knows here"),
        }
    }

    /// The bytes of a known file. Anything git does not list is refused, so
    /// an ignored secret or a path outside the root is never read.
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        if !self.files.contains_key(path) {
            bail!("`{path}` is not a file git knows here");
        }
        let full = self.root.join(path);
        if !is_regular_file(&full) {
            bail!("`{path}` is not a regular file");
        }
        fs::read(&full).with_context(|| format!("reading `{path}`"))
    }
}

/// A symlink is never followed: it could point outside the root.
fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}
