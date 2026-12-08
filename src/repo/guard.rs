//! The boundary for every path a tool receives: a model that was
//! prompt-injected may ask for `../`, `~/.ssh` or `.env`.

use super::Repo;
use crate::shown::echoed;
use anyhow::{Result, bail};
use std::path::{Component, Path, PathBuf};

/// A path inside the repository that git knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    File(String),
    /// A directory holding known files; "" is the whole repository.
    Dir(String),
}

impl Repo {
    /// `input` (relative to the root, or absolute inside it) as a known file
    /// or a directory of known files; anything else is refused. A name with
    /// blanks around it is taken as written first, then without them.
    pub fn resolve(&self, input: &str) -> Result<Target> {
        let exact = resolved(self, input);
        if exact.is_ok() {
            return exact;
        }
        resolved(self, input.trim()).or(exact)
    }

    fn relative(&self, input: &Path) -> Option<PathBuf> {
        if !input.is_absolute() {
            return normalize(input);
        }
        let lexical = normalize(input)?;
        if let Ok(inside) = lexical.strip_prefix(self.root()) {
            return Some(inside.to_path_buf());
        }
        let real = input.canonicalize().ok()?;
        let root = self.root().canonicalize().ok()?;
        real.strip_prefix(root).ok().map(Path::to_path_buf)
    }
}

/// `input` exactly as written, as `Repo::resolve` takes it.
fn resolved(repo: &Repo, input: &str) -> Result<Target> {
    let Some(relative) = repo.relative(Path::new(input)) else {
        bail!("`{}` is outside the repository", echoed(input));
    };
    let Some(path) = to_slashes(&relative) else {
        bail!("`{}` is not a path git could know", echoed(input));
    };
    if path.is_empty() {
        return Ok(Target::Dir(path));
    }
    if repo.blob(&path).is_some() {
        return Ok(Target::File(path));
    }
    if repo.files_under(&path).next().is_some() {
        return Ok(Target::Dir(path));
    }
    bail!(
        "`{}` is not a file or directory git knows here (missing, ignored or not text)",
        echoed(input)
    )
}

/// Resolves `.` and `..` by the text alone; `None` when `..` climbs above
/// where the path starts.
fn normalize(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    let mut depth = 0usize;
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                depth = depth.checked_sub(1)?;
                out.pop();
            }
            Component::Normal(part) => {
                depth += 1;
                out.push(part);
            }
        }
    }
    Some(out)
}

fn to_slashes(path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}
