//! Which repository holds a folder, found by looking rather than by
//! starting git: every hook call asks, and a git process cost as much as
//! the rest of the hook.

use crate::shown::echoed;
use anyhow::{Result, anyhow};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const GIT_DIR: &str = ".git";
/// A `.git` directory always holds it; an empty or stray one does not.
const HEAD_FILE: &str = "HEAD";
/// How a `.git` file (a worktree's, a submodule's) starts.
const GITDIR_LINE: &[u8] = b"gitdir:";

/// The top level of the repository that holds `start`: the nearest folder
/// at or above its real path with a `.git` directory, or the `.git` file a
/// worktree and a submodule have. Inside a `.git` directory there is none,
/// as git says too.
pub fn find(start: &Path) -> Result<PathBuf> {
    let outside = || {
        let start = start.to_string_lossy();
        anyhow!("`{}` is not inside a git repository", echoed(&start))
    };
    let real = fs::canonicalize(start).map_err(|_| outside())?;
    if real.components().any(|part| part.as_os_str() == GIT_DIR) {
        return Err(outside());
    }
    real.ancestors()
        .find(|dir| marks_a_repository(&dir.join(GIT_DIR)))
        .map(Path::to_path_buf)
        .ok_or_else(outside)
}

/// Whether `dot_git` is what git would take for a repository, so a folder
/// that merely holds something called `.git` is passed over.
fn marks_a_repository(dot_git: &Path) -> bool {
    match fs::metadata(dot_git) {
        Ok(meta) if meta.is_dir() => dot_git.join(HEAD_FILE).is_file(),
        Ok(meta) if meta.is_file() => starts_with_gitdir(dot_git),
        _ => false,
    }
}

/// Whether the file starts as a `.git` file does, read no further: the
/// folder may be a downloaded one, and its `.git` any size.
fn starts_with_gitdir(dot_git: &Path) -> bool {
    let mut start = [0u8; GITDIR_LINE.len()];
    File::open(dot_git).is_ok_and(|mut file| file.read_exact(&mut start).is_ok())
        && start == GITDIR_LINE
}
