//! The folder each session keeps its own files in, under the sessions
//! folder: named so no session can leave it, and readable by its owner
//! only, since what is kept there comes from a transcript.

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(unix)]
const PRIVATE_DIR_MODE: u32 = 0o700;

/// `<sessions>/<session>`, the name made plain.
pub fn of(sessions: &Path, session: &str) -> PathBuf {
    sessions.join(plain(session))
}

/// Only letters, digits, `-` and `_`, so no name can leave the folder.
pub fn plain(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                true => c,
                false => '_',
            },
        )
        .collect();
    match kept.is_empty() {
        true => "_".to_owned(),
        false => kept,
    }
}

pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, PRIVATE_DIR_MODE);
    builder.create(dir)
}
