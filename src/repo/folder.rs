//! A folder that holds repositories side by side and is none itself, the
//! way a product split over a few repositories is often checked out. It is
//! answered about as one repository whose paths start with the directory
//! of the repository they are in, `api/src/main.ts`, so a path a tool
//! returns is one the agent, started in the folder, can open as it is.
//! Each repository is scanned as itself: what its git ignores stays unread.
//!
//! A worktree checked out beside its repository, the way a pull request is
//! reviewed, holds the same files: each one it has unchanged is listed once,
//! under the repository's path, and only the files the two differ in twice.

use super::{Blob, Repo, RepoSource, git};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

const GIT_DIR: &str = ".git";

#[derive(Clone)]
pub struct Folder {
    dir: PathBuf,
    /// How long each git command of a scan may take.
    limit: Duration,
}

impl Folder {
    /// `None` when no directory right under `dir` is a repository.
    pub fn at(dir: &Path) -> Option<Folder> {
        (!repositories(dir).is_empty()).then(|| Folder {
            dir: dir.to_path_buf(),
            limit: git::CALL_LIMIT,
        })
    }

    /// The same folder, each git command of a scan stopped past `limit`.
    pub fn within(self, limit: Duration) -> Folder {
        Folder { limit, ..self }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The names of its repositories, listed now.
    pub fn repositories(&self) -> Vec<String> {
        repositories(&self.dir)
    }
}

impl RepoSource for Folder {
    /// Lists the repositories again, so one cloned since is seen, and scans
    /// them side by side: a scan is three git commands, and the slowest
    /// repository is the whole wait. One git cannot read is left out
    /// rather than taking the others down with it.
    fn scan(&self) -> Result<Repo> {
        let names = repositories(&self.dir);
        let scans: Vec<Option<Scanned>> = std::thread::scope(|scope| {
            let running: Vec<_> = names
                .iter()
                .map(|name| {
                    let dir = self.dir.join(name);
                    scope.spawn(move || Scanned::of(&dir, self.limit))
                })
                .collect();
            running
                .into_iter()
                .map(|scan| scan.join().ok().flatten())
                .collect()
        });
        let scanned: Vec<(String, Scanned)> = names
            .into_iter()
            .zip(scans)
            .filter_map(|(name, scan)| Some((name, scan?)))
            .collect();
        let copies = copies(&scanned);
        let parts = scanned
            .into_iter()
            .map(|(name, scan)| (name, scan.repo))
            .collect();
        Ok(Repo::nested(self.dir.clone(), parts).with_copies(copies))
    }
}

/// A repository of the folder and the git directory it shares with its
/// worktrees; one whose `.git` is that directory is the main checkout.
struct Scanned {
    repo: Repo,
    common: Option<PathBuf>,
    main: bool,
}

impl Scanned {
    /// One git cannot read is `None`; one whose shared directory git cannot
    /// say is a repository of its own.
    fn of(dir: &Path, limit: Duration) -> Option<Scanned> {
        let repo = Repo::scan_within(dir.to_path_buf(), limit).ok()?;
        Some(Scanned {
            repo,
            common: git::common_dir(dir, limit).ok(),
            main: dir.join(GIT_DIR).is_dir(),
        })
    }
}

/// The folder paths of the files a worktree has as they are in the
/// checkout it is listed under: the main one, or else the first by name
/// (`scanned` comes by name, and the sort keeps that order). A file
/// changed on disk has no blob id to compare by, and is kept.
fn copies(scanned: &[(String, Scanned)]) -> BTreeSet<String> {
    let mut groups: BTreeMap<&Path, Vec<&(String, Scanned)>> = BTreeMap::new();
    for entry in scanned {
        if let Some(common) = &entry.1.common {
            groups.entry(common).or_default().push(entry);
        }
    }
    let mut copies = BTreeSet::new();
    for mut group in groups.into_values() {
        group.sort_by_key(|(_, scan)| !scan.main);
        let (first, rest) = group.split_first().expect("a group has a member");
        for (name, scan) in rest {
            for (path, blob) in scan.repo.files() {
                if matches!(blob, Blob::Indexed(_)) && first.1.repo.blob(path) == Some(blob) {
                    copies.insert(format!("{name}/{path}"));
                }
            }
        }
    }
    copies
}

/// The directories right under `dir` with a `.git` of their own, by name.
/// Hidden ones are left out, and so are symlinks, which could lead out of
/// the folder.
fn repositories(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .filter(|name| std::fs::symlink_metadata(dir.join(name).join(GIT_DIR)).is_ok())
        .collect();
    names.sort();
    names
}
