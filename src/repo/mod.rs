//! The files git knows in one repository, and the only way to read them.

mod contents;
mod folder;
pub(crate) mod git;
mod guard;
mod lone;
pub(crate) mod neutral_git;
pub(crate) mod quoted;
mod real_dirs;
mod repo_path;
mod source;
mod toplevel;

pub use contents::{MAX_PARSE_BYTES, read_unless_large, unopenable};
pub use folder::Folder;
pub use git::{CALL_LIMIT, HOOK_LIMIT};
pub use guard::Target;
pub use lone::LoneFile;
pub use repo_path::RepoPath;
pub use source::{
    NoRepository, ONE_REPOSITORY, RepoSource, Root, SingleRoot, main_checkout, shared_cache,
};

use crate::shown::is_plain;
use anyhow::Result;
use real_dirs::RealDirs;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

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
    files: BTreeMap<RepoPath, Blob>,
    /// Files that are a copy of another of `files`, byte for byte: known
    /// and readable, but listed once, under the other's path.
    copies: BTreeSet<String>,
    /// What git tracks that is not a regular file - a symlink, a
    /// submodule - and every path whose name no answer could show as it is
    /// (a newline in it would start a line of the answer), and every path
    /// that would not stay inside the root (`RepoPath`): known, so a
    /// folder holding one is not empty, never listed and never read.
    unread: BTreeSet<String>,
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

    /// Lists the files of the repository whose top level is `root`, for a
    /// command or tool call.
    pub fn scan(root: PathBuf) -> Result<Repo> {
        Repo::scan_within(root, git::CALL_LIMIT)
    }

    /// Lists the files of the repository whose top level is `root`: the
    /// index and the working tree are asked at the same time, each git
    /// stopped past `limit`.
    pub fn scan_within(root: PathBuf, limit: Duration) -> Result<Repo> {
        let (entries, changes) = thread::scope(|scope| {
            let changes = scope.spawn(|| git::worktree_changes(&root, limit));
            let entries = git::index_entries(&root, limit);
            let changes = changes.join().unwrap_or_else(|panic| resume_unwind(panic));
            (entries, changes)
        });
        let mut files = BTreeMap::new();
        let mut unread = BTreeSet::new();
        // Git compares neither an unwatched entry nor an untracked file
        // with what it was: the disk is asked whether each is still a file
        // inside the root.
        let mut real = RealDirs::new(&root);
        for entry in entries? {
            let path = match listed(entry.path) {
                Ok(path) if entry.regular => path,
                Ok(path) => {
                    unread.insert(path.as_str().to_owned());
                    continue;
                }
                Err(path) => {
                    unread.insert(path);
                    continue;
                }
            };
            let blob = match (entry.stage, entry.unwatched) {
                (0, false) => Blob::Indexed(entry.sha),
                (0, true) if !real.holds_file(&path) => continue,
                _ => Blob::Changed,
            };
            files.insert(path, blob);
        }
        for change in changes? {
            match change {
                git::Change::Deleted(path) => {
                    files.remove(path.as_str());
                }
                git::Change::Modified(path) => {
                    if let Some(blob) = files.get_mut(path.as_str()) {
                        *blob = Blob::Changed;
                    }
                }
                git::Change::Untracked(path) => match listed(path) {
                    Ok(path) if real.holds_file(&path) => {
                        files.insert(path, Blob::Changed);
                    }
                    Ok(_) => {}
                    Err(path) => {
                        unread.insert(path);
                    }
                },
            }
        }
        Ok(Repo {
            root,
            files,
            copies: BTreeSet::new(),
            unread,
        })
    }

    /// Several repositories under `root` as one, each path prefixed with
    /// the directory its repository is in.
    pub fn nested(root: PathBuf, parts: Vec<(String, Repo)>) -> Repo {
        let mut files = BTreeMap::new();
        let mut unread = BTreeSet::new();
        for (dir, repo) in parts {
            let prefixed = |path: &str| format!("{dir}/{path}");
            for (path, blob) in repo.files {
                match listed(prefixed(path.as_str())) {
                    Ok(path) => {
                        files.insert(path, blob);
                    }
                    Err(path) => {
                        unread.insert(path);
                    }
                }
            }
            unread.extend(repo.unread.iter().map(|path| prefixed(path)));
        }
        Repo {
            root,
            files,
            copies: BTreeSet::new(),
            unread,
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
        let prefix = folder_prefix(dir);
        self.files
            .range::<str, _>((Bound::Included(prefix.as_str()), Bound::Unbounded))
            .map(|(path, blob)| (path.as_str(), blob))
            .take_while(move |(path, _)| path.starts_with(&prefix))
    }

    /// Whether git tracks anything inside directory `dir`, a symlink or a
    /// submodule as well as a file.
    pub fn tracks_under(&self, dir: &str) -> bool {
        let prefix = folder_prefix(dir);
        self.files_under(dir).next().is_some()
            || self
                .unread
                .range(prefix.clone()..)
                .next()
                .is_some_and(|path| path.starts_with(&prefix))
    }

    /// Whether git knows a path left out of every list for its name: a
    /// search that says it saw everything would not have seen that file.
    pub fn hides_any(&self) -> bool {
        self.unread.iter().any(|path| !is_plain(path))
    }

    pub fn blob(&self, path: &str) -> Option<&Blob> {
        self.files.get(path)
    }

    /// The checked path a known file is listed under: the only kind the
    /// disk is read by.
    fn known(&self, path: &str) -> Option<&RepoPath> {
        self.files.get_key_value(path).map(|(path, _)| path)
    }
}

/// A path git listed, when an answer could show it as it is and it stays
/// inside the root; otherwise given back, to be set aside unread.
fn listed(path: String) -> Result<RepoPath, String> {
    match is_plain(&path) {
        true => RepoPath::new(path),
        false => Err(path),
    }
}

/// `dir/`, what every path inside it starts with; "" for the whole root.
fn folder_prefix(dir: &str) -> String {
    match dir {
        "" => String::new(),
        _ => format!("{dir}/"),
    }
}
