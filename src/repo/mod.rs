//! The files git knows in one repository, and the only way to read them.

mod folder;
pub(crate) mod git;
mod guard;
mod lone;
pub(crate) mod neutral_git;
pub(crate) mod quoted;
mod real_dirs;
mod source;
mod toplevel;

pub use folder::Folder;
pub use guard::Target;
pub use lone::LoneFile;
pub use source::{NoRepository, ONE_REPOSITORY, RepoSource, Root, SingleRoot};

use crate::hash::blob_sha1_file;
use crate::regular_file::{Capped, read_capped};
use crate::shown::{echoed, is_plain};
use anyhow::{Context, Result, bail};
use real_dirs::RealDirs;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread;

/// The most bytes of a known file that are read: a larger one is told by
/// its length, never opened. Parsing a generated bundle costs time and its
/// outline helps nobody, and an untracked dump of gigabytes would be held
/// whole in memory on every scan of the repository.
pub const MAX_PARSE_BYTES: usize = 1024 * 1024;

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
    /// What git tracks that is not a regular file - a symlink, a
    /// submodule - and every path whose name no answer could show as it is
    /// (a newline in it would start a line of the answer): known, so a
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
        let mut unread = BTreeSet::new();
        // Git compares neither an unwatched entry nor an untracked file
        // with what it was: the disk is asked whether each is still a file
        // inside the root.
        let mut real = RealDirs::new(&root);
        for entry in entries? {
            if !entry.regular || !is_plain(&entry.path) {
                unread.insert(entry.path);
                continue;
            }
            let blob = match (entry.stage, entry.unwatched) {
                (0, false) => Blob::Indexed(entry.sha),
                (0, true) if !real.holds_file(&entry.path) => continue,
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
                git::Change::Untracked(path) if !is_plain(&path) => {
                    unread.insert(path);
                }
                git::Change::Untracked(path) => {
                    if real.holds_file(&path) {
                        files.insert(path, Blob::Changed);
                    }
                }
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
            let prefixed = |path: String| format!("{dir}/{path}");
            if !is_plain(&dir) {
                unread.extend(repo.files.into_keys().chain(repo.unread).map(prefixed));
                continue;
            }
            files.extend(
                repo.files
                    .into_iter()
                    .map(|(path, blob)| (prefixed(path), blob)),
            );
            unread.extend(repo.unread.into_iter().map(prefixed));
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
            .range(prefix.clone()..)
            .take_while(move |(path, _)| path.starts_with(&prefix))
            .map(|(path, blob)| (path.as_str(), blob))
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

    /// The blob id of a known file's content: the one git holds when it is
    /// unchanged, otherwise hashed from what is on disk now, a chunk at a
    /// time, whatever its length.
    pub fn blob_id(&self, path: &str) -> Result<String> {
        match self.blob(path) {
            Some(Blob::Indexed(sha)) => Ok(sha.clone()),
            Some(Blob::Changed) => {
                blob_sha1_file(&self.real_file(path)?).with_context(|| format!("hashing `{path}`"))
            }
            None => bail!("`{}` is not a file git knows here", echoed(path)),
        }
    }

    /// The bytes of a known file of at most `MAX_PARSE_BYTES`; a larger
    /// one is refused without being opened.
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        match self.read_capped(path)? {
            Capped::Bytes(bytes) => Ok(bytes),
            Capped::Larger(size) => bail!(
                "`{}` is {size} bytes, past the {MAX_PARSE_BYTES} codeglance reads",
                echoed(path)
            ),
        }
    }

    /// The bytes of a known file, or `None`, without opening it, when it is
    /// past `MAX_PARSE_BYTES`: what an outline takes as too large.
    pub fn read_unless_large(&self, path: &str) -> Result<Option<Vec<u8>>> {
        Ok(match self.read_capped(path)? {
            Capped::Bytes(bytes) => Some(bytes),
            Capped::Larger(_) => None,
        })
    }

    fn read_capped(&self, path: &str) -> Result<Capped> {
        read_capped(&self.real_file(path)?, MAX_PARSE_BYTES as u64)
            .with_context(|| format!("reading `{}`", echoed(path)))
    }

    /// Where a known file is on disk. Anything git does not list is
    /// refused, so an ignored secret or a path outside the root is never
    /// read.
    fn real_file(&self, path: &str) -> Result<PathBuf> {
        if !self.files.contains_key(path) {
            bail!("`{}` is not a file git knows here", echoed(path));
        }
        if !RealDirs::new(&self.root).holds_file(path) {
            bail!(
                "`{}` is not a regular file inside the repository",
                echoed(path)
            );
        }
        Ok(self.root.join(path))
    }
}

/// `dir/`, what every path inside it starts with; "" for the whole root.
fn folder_prefix(dir: &str) -> String {
    match dir {
        "" => String::new(),
        _ => format!("{dir}/"),
    }
}
