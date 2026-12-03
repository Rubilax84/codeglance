//! A file outside the repository, named on the command line to try a
//! snippet. Only a file no git repository holds is read: one inside
//! another repository goes through that repository's own guard instead.

use crate::outlines::MAX_PARSE_BYTES;
use crate::repo::Repo;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};

/// The bytes of `input` when it is a regular file outside every git
/// repository (an ignored file of this one included).
pub fn read(input: &str) -> Result<Vec<u8>> {
    let path = PathBuf::from(input);
    let meta = fs::symlink_metadata(&path)
        .with_context(|| format!("`{input}` is neither in the repository nor a readable file"))?;
    if !meta.is_file() {
        bail!("`{input}` is not a regular file");
    }
    let real = path.canonicalize()?;
    let parent = real.parent().unwrap_or(Path::new("/"));
    if Repo::toplevel(parent).is_ok() {
        bail!("`{input}` is in a git repository but not a file git knows here (ignored?)");
    }
    if meta.len() > MAX_PARSE_BYTES as u64 {
        bail!("`{input}` is larger than {MAX_PARSE_BYTES} bytes");
    }
    fs::read(&real).with_context(|| format!("reading `{input}`"))
}
