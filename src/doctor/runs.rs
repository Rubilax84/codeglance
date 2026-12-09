//! Whether the program a registration or a hook runs is there to run:
//! located as a shell would (`program::locate`), with the `PATH` this
//! command was started with, which may not be the agent's own.

use super::shown_path::shown_path;
use crate::program::{Located, locate};
use crate::shown::echoed;
use std::ffi::OsString;
use std::path::PathBuf;

/// What went wrong, and what to do about it.
pub struct Broken {
    pub detail: String,
    pub hint: String,
}

/// Where the program of `command` runs from, or why it would not run.
pub fn runs(
    command: &str,
    path: Option<&OsString>,
    home: Option<&PathBuf>,
) -> Result<String, Broken> {
    let shown = |file: &PathBuf| shown_path(file, home.map(PathBuf::as_path));
    match locate(command, path.map(OsString::as_os_str)) {
        Located::Runnable(file) => Ok(shown(&file)),
        Located::NotRunnable(file) => Err(Broken {
            detail: format!("{} is not executable", shown(&file)),
            hint: format!("chmod +x {}", shown(&file)),
        }),
        Located::Missing => Err(Broken {
            detail: format!("`{}` is not found (as a path, or on PATH)", echoed(command)),
            hint: "install codeglance (README: Install), or register it by its full path".into(),
        }),
    }
}
