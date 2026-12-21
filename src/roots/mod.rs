//! Which repository a tool call answers about: the one the server was
//! started in, or one at or under it the call names by its absolute path
//! (a repository inside a folder of them, or nested in the served one). A
//! repository elsewhere on the machine is refused: a prompt-injected model
//! could otherwise read any repository the user has, past every guard of
//! the served one.
//! The others are kept in a small least-recently-used map, so asking about
//! a repository again costs nothing, and the map never grows past `CAP`.

mod locate;

use crate::embed::Embedder;
use crate::repo::{Folder, ONE_REPOSITORY, Root};
use crate::review::Review;
use crate::search::Search;
use crate::shown::echoed;
use crate::tools::Tools;
use anyhow::{Context, Result, bail};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The most other repositories kept; the least recently asked about goes first.
pub const CAP: usize = 4;
/// Why `repo` names nothing when the server stands in no repository.
const NOWHERE: &str = "`repo` names a repository under the folder the server serves, and this \
server serves none. For a known project use `codeglance --repo DIR find NAME`";

/// What one call is answered with: the tools, the search when there is a
/// model, and, for a repository other than the served one, where it is.
#[derive(Clone)]
pub struct Chosen {
    pub(crate) memory: Arc<crate::server::memory::Memory>,
    pub tools: Arc<Tools>,
    pub search: Option<Arc<Search>>,
    /// The review of the repository; none for a folder of them.
    pub review: Option<Arc<Review>>,
    elsewhere: Option<PathBuf>,
}

impl Chosen {
    /// `answer` as the agent should read it: from another repository, it
    /// says which, so it is never taken for the served one's.
    pub fn named(&self, answer: Result<String>) -> Result<String> {
        let Some(dir) = &self.elsewhere else {
            return answer;
        };
        let label = format!("repo: {}", dir.display());
        match answer {
            Ok(text) => Ok(format!("{label}\n{text}")),
            Err(error) => Err(error.context(label)),
        }
    }
}

/// The folder a session answers about, found from where it stands: the
/// repository that holds it, or the folder of repositories it is. A
/// repository is within reach at or under it, never beside or above it.
/// The server refuses `repo` past it; the hooks stay silent past it, since
/// a hook answers before the agent's harness asks the user anything.
#[derive(Clone, Debug)]
pub struct Reach {
    dir: PathBuf,
}

impl Reach {
    /// The reach of `dir`, the top level found where the server started.
    fn at(dir: &Path) -> Reach {
        Reach {
            dir: canonical(dir),
        }
    }

    /// The reach of a hook event's `cwd`; `None` when it is relative, or
    /// stands in no repository and is no folder of them.
    pub fn of_cwd(cwd: &Path) -> Option<Reach> {
        if !cwd.is_absolute() {
            return None;
        }
        Some(Reach::at(Root::find(cwd).ok()?.dir()))
    }

    /// Whether `dir`, a repository's top level, is at or under the reach,
    /// compared by real paths: a link inside that leads out is outside.
    pub fn holds(&self, dir: &Path) -> bool {
        dir.canonicalize()
            .is_ok_and(|real| real.starts_with(&self.dir))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

pub struct Roots {
    reach: Option<Reach>,
    /// Whether the served folder is a folder of repositories, not one.
    folder: bool,
    served: Chosen,
    embedder: Option<Arc<dyn Embedder>>,
    /// Least recently used first.
    others: Mutex<Vec<(PathBuf, Chosen)>>,
}

impl Roots {
    /// `served_dir` is where the server was started, none outside every
    /// repository; `embedder` is what search over another root is built on,
    /// the one already loaded for the served one.
    pub fn new(
        served_dir: Option<&Path>,
        tools: Tools,
        search: Option<Search>,
        embedder: Option<Arc<dyn Embedder>>,
    ) -> Roots {
        Roots {
            reach: served_dir.map(Reach::at),
            folder: served_dir
                .is_some_and(|dir| Root::find(dir).is_ok_and(|root| root.repository().is_none())),
            served: Chosen {
                memory: Default::default(),
                tools: Arc::new(tools),
                search: search.map(Arc::new),
                review: None,
                elsewhere: None,
            },
            embedder,
            others: Mutex::new(Vec::new()),
        }
    }

    /// The served repository with its `review`, that of the repository the
    /// server was started in.
    pub fn reviewing(mut self, review: Option<Review>) -> Roots {
        self.served.review = review.map(Arc::new);
        self
    }

    pub(crate) fn has_root(&self) -> bool {
        self.reach.is_some()
    }

    /// Whether the served repository can be searched.
    pub fn searches(&self) -> bool {
        self.served.search.is_some()
    }

    /// The served repository's tools without `repo`; with it, those of the
    /// repository or folder of repositories it names, which are the served
    /// ones when that is where the server stands.
    pub fn choose(&self, repo: Option<&str>) -> Result<Chosen> {
        let Some(repo) = repo else {
            return Ok(self.served.clone());
        };
        // Without a served root, reject before resolving any client-supplied path.
        if !self.has_root() {
            bail!(NOWHERE);
        }
        self.chosen_for(Root::find(&canonical_absolute(repo)?)?, repo)
    }

    /// `choose(repo)` for a call that carries a path (`path`: a file or
    /// directory, absolute or from the served folder). Where the server
    /// serves a folder of repositories the path is checked as `repo` is:
    /// outside the folder, or in another repository than `repo` names, it
    /// is refused. The tools are still the served ones, which see every
    /// repository of the folder side by side.
    pub fn choose_at(&self, repo: Option<&str>, path: Option<&str>) -> Result<Chosen> {
        self.located(repo, path)?;
        self.choose(repo)
    }

    /// `choose_at` for a call that reads the changes of one repository
    /// (a review, the uses of a name): in a folder of repositories that
    /// one is the `repo` named, or the one `path` leads into; with neither
    /// the answer is the list of the repositories to pick from.
    pub fn choose_one(&self, repo: Option<&str>, path: Option<&str>) -> Result<Chosen> {
        let by_path = self.located(repo, path)?;
        let chosen = match (repo, by_path) {
            (None, Some(top)) => self.chosen_for(Root::find(&top)?, &top.to_string_lossy())?,
            _ => self.choose(repo)?,
        };
        match (chosen.review.is_some(), self.folder) {
            (false, true) => bail!("{ONE_REPOSITORY}; here: {}", self.repositories()),
            _ => Ok(chosen),
        }
    }

    /// The repository of the served folder `path` leads into, when the
    /// server serves a folder of them and the path names one; refused
    /// when it leaves the folder, or when `repo` names another.
    fn located(&self, repo: Option<&str>, path: Option<&str>) -> Result<Option<PathBuf>> {
        let (Some(reach), Some(path), true) = (&self.reach, path, self.folder) else {
            return Ok(None);
        };
        // From `repo`, a relative path is its own.
        if repo.is_some() && !Path::new(path).is_absolute() {
            return Ok(None);
        }
        let Some(top) = locate::repository_of(reach.dir(), path)? else {
            return Ok(None);
        };
        if let Some(repo) = repo {
            let named = canonical(Root::find(&canonical_absolute(repo)?)?.dir());
            if !top.starts_with(&named) {
                bail!(
                    "`repo` `{}` contradicts `path` `{}`, which is in {}: name one of them",
                    echoed(repo),
                    echoed(path),
                    top.display()
                );
            }
        }
        Ok(Some(top))
    }

    /// The repositories of the served folder, by name, for a line that
    /// tells which to pick.
    fn repositories(&self) -> String {
        let names = self
            .reach
            .as_ref()
            .and_then(|reach| Folder::at(reach.dir()))
            .map(|folder| folder.repositories())
            .unwrap_or_default();
        names.join(", ")
    }

    /// The tools of `root`, `named` as the caller asked for it: refused
    /// outside the served folder, the served ones when it is that.
    fn chosen_for(&self, root: Root, named: &str) -> Result<Chosen> {
        let dir = canonical(root.dir());
        self.inside(&dir, named)?;
        if self.reach.as_ref().map(Reach::dir) == Some(dir.as_path()) {
            return Ok(self.served.clone());
        }
        if let Some(kept) = self.touch(&dir) {
            return Ok(kept);
        }
        let built = Chosen {
            memory: Default::default(),
            tools: Arc::new(Tools::standard(&root)),
            search: self
                .embedder
                .clone()
                .map(|embedder| Arc::new(Search::standard(&root, embedder))),
            review: root
                .repository()
                .map(|repository| Arc::new(Review::standard(repository.to_path_buf()))),
            elsewhere: Some(dir.clone()),
        };
        Ok(self.keep(dir, built))
    }

    /// Refuses `dir`, the real top level `repo` led to (what holds the
    /// folder asked about, not only that folder), unless it is at or under
    /// the served folder.
    fn inside(&self, dir: &Path, repo: &str) -> Result<()> {
        let Some(served) = &self.reach else {
            bail!(NOWHERE);
        };
        if !served.holds(dir) {
            bail!(
                "`repo` `{}` is outside {}, the folder this server serves: `repo` names only a \
                 repository at or under it",
                echoed(repo),
                served.dir().display()
            );
        }
        Ok(())
    }

    /// The kept entry for `dir`, now the most recently used.
    fn touch(&self, dir: &Path) -> Option<Chosen> {
        let mut others = self.lock();
        let at = others.iter().position(|(kept, _)| kept == dir)?;
        Some(promote(&mut others, at))
    }

    /// `built` kept as the most recently used, the oldest dropped past
    /// `CAP`; the entry another call kept meanwhile wins, so two calls
    /// share one set of tools.
    fn keep(&self, dir: PathBuf, built: Chosen) -> Chosen {
        let mut others = self.lock();
        if let Some(at) = others.iter().position(|(kept, _)| *kept == dir) {
            return promote(&mut others, at);
        }
        if others.len() >= CAP {
            others.remove(0);
        }
        others.push((dir, built.clone()));
        built
    }

    /// Never held while a tool runs.
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(PathBuf, Chosen)>> {
        self.others.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The entry at `at` moved to the most recently used place.
fn promote(others: &mut Vec<(PathBuf, Chosen)>, at: usize) -> Chosen {
    let entry = others.remove(at);
    let chosen = entry.1.clone();
    others.push(entry);
    chosen
}

/// `repo` as a real path: absolute, with no `..` to walk out of where it
/// seems to be, and existing.
fn canonical_absolute(repo: &str) -> Result<PathBuf> {
    let path = Path::new(repo);
    if !path.is_absolute() {
        bail!("`repo` must be an absolute path, not `{}`", echoed(repo));
    }
    if path.components().any(|part| part == Component::ParentDir) {
        bail!("`repo` must not contain `..`: `{}`", echoed(repo));
    }
    path.canonicalize()
        .with_context(|| format!("`repo` `{}` does not exist", echoed(repo)))
}

fn canonical(dir: &Path) -> PathBuf {
    dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook::tests::mark_repository;

    #[test]
    fn a_cwd_reaches_its_repository_or_the_folder_of_them_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let (one, two) = (folder.path().join("one"), folder.path().join("two"));
        mark_repository(&one);
        mark_repository(&two);
        std::fs::create_dir(one.join("src")).unwrap();
        let reach = Reach::of_cwd(&one.join("src")).unwrap();
        assert!(reach.holds(&one));
        assert!(!reach.holds(&two), "a repository beside it");
        assert!(!reach.holds(folder.path()), "the folder above it");
        assert!(!reach.holds(&one.join("missing")), "nothing there");
        std::os::unix::fs::symlink(&two, one.join("link")).unwrap();
        assert!(!reach.holds(&one.join("link")), "a link that leads out");
        let folder_reach = Reach::of_cwd(folder.path()).unwrap();
        assert!(folder_reach.holds(&one) && folder_reach.holds(&two));
    }

    #[test]
    fn a_relative_cwd_or_one_outside_every_repository_reaches_nothing() {
        let empty = tempfile::tempdir().unwrap();
        assert!(Reach::of_cwd(empty.path()).is_none());
        // `src` is a folder of this repository, from where the tests run.
        assert!(Reach::of_cwd(Path::new("src")).is_none());
    }
}
