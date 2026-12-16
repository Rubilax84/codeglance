//! Which repository of a folder of them a call's path leads into, so a
//! path is enough to say it and `repo` is not needed. Judged by real
//! paths and never past the folder: a `..`, or a link that leads out, is
//! refused as `repo` is.

use crate::repo::Repo;
use crate::shown::echoed;
use anyhow::{Result, bail};
use std::path::{Component, Path, PathBuf};

/// The top level of the repository of `folder` that `given` (absolute, or
/// from `folder`) leads into; `None` when it names no repository of it - a
/// project name, a path inside the repository the call is about, the
/// folder itself. `folder` is a real path.
pub(super) fn repository_of(folder: &Path, given: &str) -> Result<Option<PathBuf>> {
    let path = Path::new(given);
    if given.is_empty() {
        return Ok(None);
    }
    if path.components().any(|part| part == Component::ParentDir) {
        bail!("`path` must not contain `..`: `{}`", echoed(given));
    }
    let joined = match path.is_absolute() {
        true => path.to_path_buf(),
        false => folder.join(path),
    };
    let real = match joined.canonicalize() {
        Ok(real) => real,
        Err(_) if path.is_absolute() => bail!("`path` `{}` does not exist", echoed(given)),
        // Not there from the folder: a project's name, or a file of the
        // repository the call is about.
        Err(_) => return Ok(None),
    };
    if !real.starts_with(folder) {
        bail!(
            "`path` `{}` is outside {}, the folder this server serves: `path` names only \
             what is at or under it",
            echoed(given),
            folder.display()
        );
    }
    Ok(Repo::toplevel(&real)
        .ok()
        .filter(|top| top != folder && top.starts_with(folder)))
}
