//! Where the sessions of Claude Code and their per-session files are: the
//! folder each session keeps its own files in (`session_dir`, read by the
//! board, the read guard and the other hooks), a project's transcripts
//! (`project`), which `stats` and the neighbours read, and which profile's
//! transcripts `stats` reads (`profile`, asking `envai`), and the arm of
//! the orientation experiment each subagent was drawn into (`arm`); and
//! where Codex keeps its sessions (`codex`) and which Codex session runs a
//! command (`codex_env`).

pub mod arm;
pub mod codex;
pub mod codex_env;
pub mod envai;
pub mod outside_hints;
pub mod profile;
pub mod project;
pub(crate) mod session_dir;

use crate::home::home;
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

/// `$HOME/.cache/codeglance/sessions`, or `None` without a home directory.
pub fn sessions_dir() -> Option<PathBuf> {
    home().map(|home| home.join(SESSIONS_DIR))
}

/// How many characters of a session's name tell it from the others in a
/// list.
const SHORT_NAME_CHARS: usize = 8;

/// The start of a session's name, as lists show it.
pub fn short_name(name: &str) -> String {
    name.chars().take(SHORT_NAME_CHARS).collect()
}

/// The name of the folder of `session`'s subagent `agent`: a subagent
/// keeps files of its own beside its session's.
pub fn subagent_name(session: &str, agent: &str) -> String {
    format!("{session}-agent-{agent}")
}

pub fn session_name(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}
