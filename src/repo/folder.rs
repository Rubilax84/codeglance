//! A folder that holds repositories side by side and is none itself, the
//! way a product split over a few repositories is often checked out. It is
//! answered about as one repository whose paths start with the directory
//! of the repository they are in, `api/src/main.ts`, so a path a tool
//! returns is one the agent, started in the folder, can open as it is.
//! Each repository is scanned as itself: what its git ignores stays unread.

use super::{Repo, RepoSource};
use anyhow::Result;
use std::path::{Path, PathBuf};

const GIT_DIR: &str = ".git";

#[derive(Clone)]
pub struct Folder {
    dir: PathBuf,
}

impl Folder {
    /// `None` when no directory right under `dir` is a repository.
    pub fn at(dir: &Path) -> Option<Folder> {
        (!repositories(dir).is_empty()).then(|| Folder {
            dir: dir.to_path_buf(),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl RepoSource for Folder {
    /// Lists the repositories again, so one cloned since is seen, and scans
    /// them side by side: a scan is two git commands, and the slowest
    /// repository is the whole wait. One git cannot read is left out
    /// rather than taking the others down with it.
    fn scan(&self) -> Result<Repo> {
        let names = repositories(&self.dir);
        let scans: Vec<Option<Repo>> = std::thread::scope(|scope| {
            let running: Vec<_> = names
                .iter()
                .map(|name| {
                    let dir = self.dir.join(name);
                    scope.spawn(move || Repo::scan(dir).ok())
                })
                .collect();
            running
                .into_iter()
                .map(|scan| scan.join().ok().flatten())
                .collect()
        });
        let parts = names
            .into_iter()
            .zip(scans)
            .filter_map(|(name, repo)| Some((name, repo?)))
            .collect();
        Ok(Repo::nested(self.dir.clone(), parts))
    }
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
