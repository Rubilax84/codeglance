//! Which repository a tool call answers about: the one the server was
//! started in, or one at or under it the call names by its absolute path
//! (a repository inside a folder of them, or nested in the served one). A
//! repository elsewhere on the machine is refused: a prompt-injected model
//! could otherwise read any repository the user has, past every guard of
//! the served one.
//! The others are kept in a small least-recently-used map, so asking about
//! a repository again costs nothing, and the map never grows past `CAP`.

use crate::embed::Embedder;
use crate::repo::Root;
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
server serves none";

/// What one call is answered with: the tools, the search when there is a
/// model, and, for a repository other than the served one, where it is.
#[derive(Clone)]
pub struct Chosen {
    pub tools: Arc<Tools>,
    pub search: Option<Arc<Search>>,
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

pub struct Roots {
    served_dir: Option<PathBuf>,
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
            served_dir: served_dir.map(canonical),
            served: Chosen {
                tools: Arc::new(tools),
                search: search.map(Arc::new),
                elsewhere: None,
            },
            embedder,
            others: Mutex::new(Vec::new()),
        }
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
        let root = Root::find(&canonical_absolute(repo)?)?;
        let dir = canonical(root.dir());
        self.inside(&dir, repo)?;
        if self.served_dir.as_deref() == Some(dir.as_path()) {
            return Ok(self.served.clone());
        }
        if let Some(kept) = self.touch(&dir) {
            return Ok(kept);
        }
        let built = Chosen {
            tools: Arc::new(Tools::standard(&root)),
            search: self
                .embedder
                .clone()
                .map(|embedder| Arc::new(Search::standard(&root, embedder))),
            elsewhere: Some(dir.clone()),
        };
        Ok(self.keep(dir, built))
    }

    /// Refuses `dir`, the real top level `repo` led to (what holds the
    /// folder asked about, not only that folder), unless it is at or under
    /// the served folder.
    fn inside(&self, dir: &Path, repo: &str) -> Result<()> {
        let Some(served) = &self.served_dir else {
            bail!(NOWHERE);
        };
        if !dir.starts_with(served) {
            bail!(
                "`repo` `{}` is outside {}, the folder this server serves: `repo` names only a \
                 repository at or under it",
                echoed(repo),
                served.display()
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
