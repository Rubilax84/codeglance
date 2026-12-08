//! Where the sessions of Claude Code and their per-session files are: the
//! folder each session keeps its own files in (`session_dir`, read by the
//! board, the reread guard and the other hooks), and a project's
//! transcripts (`project`), which `stats` and the neighbours read.

pub mod project;
pub(crate) mod session_dir;

pub use session_dir::{SESSIONS_CAP, drop_older_formats, prune, tidy, trim};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where each session's folder is kept, under the home directory.
pub const SESSIONS_DIR: &str = ".cache/codeglance/sessions";
/// How long a session's folder outlives its last write: past the half year
/// a transcript can be kept.
pub const SESSIONS_KEPT: Duration = Duration::from_secs(200 * 24 * 60 * 60);
/// How many of a project's latest sessions `stats` counts when not told.
pub const LATEST_SESSIONS: usize = 10;
const HOME_ENV: &str = "HOME";

/// `$HOME/.cache/codeglance/sessions`, or `None` without a home directory.
pub fn sessions_dir() -> Option<PathBuf> {
    std::env::var_os(HOME_ENV).map(|home| PathBuf::from(home).join(SESSIONS_DIR))
}

/// How many characters of a session's name tell it from the others in a
/// list.
const SHORT_NAME_CHARS: usize = 8;

/// The start of a session's name, as lists show it.
pub fn short_name(name: &str) -> String {
    name.chars().take(SHORT_NAME_CHARS).collect()
}

pub fn session_name(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}
