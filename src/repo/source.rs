//! Where the tools get the repository they answer about: one root, or a
//! folder of repositories seen as one (`Folder`). The tools and the
//! outline cache are the same for both, since the cache is keyed by a
//! blob's content, not its path.

use super::{Folder, Repo, git};
use crate::cache_dir::CacheDir;
use crate::shown::echoed;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use std::time::Duration;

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
    /// How long each git command of a scan may take.
    limit: Duration,
}

impl SingleRoot {
    /// For a command or tool call.
    pub fn new(root: PathBuf) -> SingleRoot {
        SingleRoot::within(root, git::CALL_LIMIT)
    }

    /// Each git command of a scan stopped past `limit`.
    pub fn within(root: PathBuf, limit: Duration) -> SingleRoot {
        SingleRoot { root, limit }
    }
}

impl RepoSource for SingleRoot {
    fn scan(&self) -> Result<Repo> {
        Repo::scan_within(self.root.clone(), self.limit)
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

    /// Where what is made from a file's content alone and costs a model
    /// to make (its vectors) is kept: one folder for a repository and
    /// every worktree of it (`shared_cache`), so a worktree never embeds
    /// again a file the main checkout or a sibling embedded. A folder of
    /// repositories keeps its own.
    pub fn shared_cache(&self) -> CacheDir {
        match self {
            Root::Repository(root) => shared_cache(root),
            Root::Folder(_) => self.cache(),
        }
    }

    /// The repository's top level; `None` for a folder of them.
    pub fn repository(&self) -> Option<&Path> {
        match self {
            Root::Repository(root) => Some(root),
            Root::Folder(_) => None,
        }
    }

    /// Its files, for a command or tool call.
    pub fn source(&self) -> Box<dyn RepoSource> {
        self.source_within(git::CALL_LIMIT)
    }

    /// Its files, each git command of a scan stopped past `limit`.
    pub fn source_within(&self, limit: Duration) -> Box<dyn RepoSource> {
        match self {
            Root::Repository(root) => Box::new(SingleRoot::within(root.clone(), limit)),
            Root::Folder(folder) => Box::new(folder.clone().within(limit)),
        }
    }
}

/// The cache folder of the main checkout of the repository at `root`,
/// found from the git directory its worktrees share: the main checkout's
/// own folder, so nothing moves for a repository without worktrees. A
/// bare repository's worktrees share the bare one's; when git cannot say,
/// `root`'s own. Safe to share: an entry is keyed by the blob id of the
/// content it was made from, checked against that content when written.
pub fn shared_cache(root: &Path) -> CacheDir {
    CacheDir::of(&main_checkout(root))
}

/// The directory whose cache folder `shared_cache` is: the main checkout
/// of the repository at `root`, or `root` when git cannot say.
pub fn main_checkout(root: &Path) -> PathBuf {
    let main = git::common_dir(root, git::CALL_LIMIT).ok().map(|common| {
        match common.file_name() == Some(GIT_DIR.as_ref()) {
            true => common.parent().map_or(common.clone(), Path::to_path_buf),
            false => common,
        }
    });
    main.unwrap_or_else(|| root.to_path_buf())
}

/// The name of a checkout's git directory.
const GIT_DIR: &str = ".git";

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
            "{}: start the agent inside a git repository, or in a folder of them. For a known project use `codeglance --repo DIR find NAME`",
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
