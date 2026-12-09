//! The bytes of a known file, and the id of its content: only what git
//! lists, inside the root, and never more than `MAX_PARSE_BYTES` read.

use super::real_dirs::RealDirs;
use super::{Blob, Repo};
use crate::hash::blob_sha1_file;
use crate::regular_file::{self, Capped, Links};
use crate::shown::echoed;
use anyhow::{Context, Result, bail};
use std::path::PathBuf;

/// The most bytes of a known file that are read: a larger one is told by
/// its length, never opened. Parsing a generated bundle costs time and its
/// outline helps nobody, and an untracked dump of gigabytes would be held
/// whole in memory on every scan of the repository.
pub const MAX_PARSE_BYTES: usize = 1024 * 1024;

impl Repo {
    /// The blob id of a known file's content: the one git holds when it is
    /// unchanged, otherwise hashed from what is on disk now, a chunk at a
    /// time, whatever its length.
    pub fn blob_id(&self, path: &str) -> Result<String> {
        match self.blob(path) {
            Some(Blob::Indexed(sha)) => Ok(sha.clone()),
            Some(Blob::Changed) => {
                regular_file::open_regular(&real_file(self, path)?, Links::Refuse)
                    .and_then(blob_sha1_file)
                    .with_context(|| format!("hashing `{}`", echoed(path)))
            }
            None => bail!("`{}` is not a file git knows here", echoed(path)),
        }
    }

    /// The known files changed on disk that cannot be opened now: replaced
    /// by a symlink or a FIFO, or not readable by this user. Git cannot hash
    /// one either, and a diff of the working tree fails on it whole.
    pub fn unopenable(&self) -> Vec<&str> {
        self.files()
            .filter(|(_, blob)| **blob == Blob::Changed)
            .map(|(path, _)| path)
            .filter(|path| {
                real_file(self, path)
                    .and_then(|file| Ok(regular_file::open_regular(&file, Links::Refuse)?))
                    .is_err()
            })
            .collect()
    }

    /// The bytes of a known file of at most `MAX_PARSE_BYTES`; a larger
    /// one is refused without being opened.
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        match read_capped(self, path)? {
            Capped::Bytes(bytes) => Ok(bytes),
            Capped::Larger(size) => bail!(
                "`{}` is {size} bytes, past the {MAX_PARSE_BYTES} codeglance reads",
                echoed(path)
            ),
        }
    }
}

/// The bytes of the known file `path` of `repo`, or `None`, without
/// opening it, when it is past `MAX_PARSE_BYTES`: what an outline takes as
/// too large.
pub fn read_unless_large(repo: &Repo, path: &str) -> Result<Option<Vec<u8>>> {
    Ok(match read_capped(repo, path)? {
        Capped::Bytes(bytes) => Some(bytes),
        Capped::Larger(_) => None,
    })
}

fn read_capped(repo: &Repo, path: &str) -> Result<Capped> {
    regular_file::read_capped(
        &real_file(repo, path)?,
        MAX_PARSE_BYTES as u64,
        Links::Refuse,
    )
    .with_context(|| format!("reading `{}`", echoed(path)))
}

/// Where a known file is on disk. Anything git does not list is refused,
/// so an ignored secret is never read, and what it lists is reached only
/// by its checked `RepoPath`, so never a path outside the root.
fn real_file(repo: &Repo, path: &str) -> Result<PathBuf> {
    let Some(path) = repo.known(path) else {
        bail!("`{}` is not a file git knows here", echoed(path));
    };
    if !RealDirs::new(repo.root()).holds_file(path) {
        bail!(
            "`{}` is not a regular file inside the repository",
            echoed(path.as_str())
        );
    }
    Ok(path.under(repo.root()))
}
