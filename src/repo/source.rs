//! Where the tools get the repository they answer about: one root, or a
//! folder of repositories seen as one (`Folder`). The tools and the
//! outline cache are the same for both, since the cache is keyed by a
//! blob's content, not its path.

use super::{Folder, Repo};
use crate::cache_dir::CacheDir;
use crate::shown::echoed;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

/// Why a command or tool that reads one repository's changes refuses a
/// folder of them.
pub const ONE_REPOSITORY: &str =
    "this reads the changes of one repository: run it inside the repository";

pub trait RepoSource: Send + Sync {
    /// A fresh snapshot, so an edit made a second ago is seen.
    fn scan(&self) -> Result<Repo>;
}

/// The one repository whose top level is `root`.
pub struct SingleRoot {
    root: PathBuf,
}

impl SingleRoot {
    pub fn new(root: PathBuf) -> SingleRoot {
        SingleRoot { root }
    }
}

impl RepoSource for SingleRoot {
    fn scan(&self) -> Result<Repo> {
        Repo::scan(self.root.clone())
    }
}

/// What codeglance answers about, found from where it was started.
#[derive(Clone)]
pub enum Root {
    Repository(PathBuf),
    Folder(Folder),
}

impl Root {
    /// The repository `start` is in; outside one, the folder of
    /// repositories `start` is.
    pub fn find(start: &Path) -> Result<Root> {
        if let Ok(top) = Repo::toplevel(start) {
            return Ok(Root::Repository(top));
        }
        match Folder::at(start) {
            Some(folder) => Ok(Root::Folder(folder)),
            None => bail!("{}", not_here(start)),
        }
    }

    /// What the paths are relative to.
    pub fn dir(&self) -> &Path {
        match self {
            Root::Repository(root) => root,
            Root::Folder(folder) => folder.dir(),
        }
    }

    /// Where the caches of what it answers about are kept, outside it.
    pub fn cache(&self) -> CacheDir {
        CacheDir::of(self.dir())
    }

    /// The repository's top level; `None` for a folder of them.
    pub fn repository(&self) -> Option<&Path> {
        match self {
            Root::Repository(root) => Some(root),
            Root::Folder(_) => None,
        }
    }

    pub fn source(&self) -> Box<dyn RepoSource> {
        match self {
            Root::Repository(root) => Box::new(SingleRoot::new(root.clone())),
            Root::Folder(folder) => Box::new(folder.clone()),
        }
    }
}

/// Where codeglance was started outside every repository. The server
/// still starts, so the agent learns from each answer where it stands and
/// what to do, instead of finding no tools at all.
pub struct NoRepository {
    start: PathBuf,
}

impl NoRepository {
    pub fn new(start: PathBuf) -> NoRepository {
        NoRepository { start }
    }
}

impl RepoSource for NoRepository {
    fn scan(&self) -> Result<Repo> {
        bail!(
            "{}: start the agent inside a git repository, or in a folder of them",
            not_here(&self.start)
        )
    }
}

fn not_here(start: &Path) -> String {
    format!(
        "`{}` is not inside a git repository, and no directory right under it is one",
        echoed(&start.to_string_lossy())
    )
}
