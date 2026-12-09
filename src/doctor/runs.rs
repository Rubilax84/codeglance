//! Whether the program a registration or a hook runs is there to run, and
//! whether it is this codeglance: located as a shell would
//! (`program::locate`), with the `PATH` this command was started with,
//! which may not be the agent's own, and compared with this binary by
//! path alone. The other program is never run.

use super::Check;
use super::shown_path::shown_path;
use crate::program::{Located, locate};
use crate::shown::echoed;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const ANOTHER_HINT: &str = "register the codeglance on PATH again: `envai codeglance on <profile>`, \
or as the README's Add it to Claude Code (or Codex, Antigravity) says";

/// What a command is looked up with.
#[derive(Debug, Clone, Default)]
pub struct Lookup {
    /// The `PATH` a bare command is looked up in.
    pub path: Option<OsString>,
    pub home: Option<PathBuf>,
    /// This binary (`std::env::current_exe`); `None` when it cannot be told.
    pub this: Option<PathBuf>,
}

impl Lookup {
    pub fn shown(&self, path: &Path) -> String {
        shown_path(path, self.home.as_deref())
    }

    /// The check `name` of `command`, what was found of it said first as
    /// `context`: fine when it runs this binary, a warning when it runs
    /// another codeglance, a failure when it would not run.
    pub fn check(&self, name: &str, context: &str, command: &str) -> Check {
        match locate(command, self.path.as_deref()) {
            Located::Runnable(file) if self.is_this(&file) => {
                Check::ok(name, format!("{context}: runs {}", self.shown(&file)))
            }
            Located::Runnable(file) => Check::warn(
                name,
                format!(
                    "{context}: runs another codeglance than this one ({})",
                    self.shown(&file)
                ),
                ANOTHER_HINT,
            ),
            Located::NotRunnable(file) => Check::fail(
                name,
                format!("{context}, but {} is not executable", self.shown(&file)),
                format!("chmod +x {}", self.shown(&file)),
            ),
            Located::Missing => Check::fail(
                name,
                format!(
                    "{context}, but `{}` is not found (as a path, or on PATH)",
                    echoed(command)
                ),
                "install codeglance (README: Install), or register it by its full path",
            ),
        }
    }

    /// Whether `file` is this binary, links resolved; any file is when
    /// this binary cannot be told.
    fn is_this(&self, file: &Path) -> bool {
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.this
            .as_deref()
            .is_none_or(|this| real(this) == real(file))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::doctor::State;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn runnable(file: &Path) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn this_binary_by_any_link_is_fine_and_another_is_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let (this, other) = (
            dir.path().join("a/codeglance"),
            dir.path().join("b/codeglance"),
        );
        runnable(&this);
        runnable(&other);
        let link = dir.path().join("bin/codeglance");
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&this, &link).unwrap();
        let lookup = Lookup {
            path: Some(link.parent().unwrap().into()),
            home: Some(dir.path().to_path_buf()),
            this: Some(this.clone()),
        };
        let same = lookup.check("x", "found", "codeglance");
        assert_eq!(same.state, State::Ok, "{same:?}");
        assert_eq!(same.detail, "found: runs ~/bin/codeglance");
        let another = lookup.check("x", "found", other.to_str().unwrap());
        assert_eq!(another.state, State::Warn, "{another:?}");
        assert_eq!(
            another.detail,
            "found: runs another codeglance than this one (~/b/codeglance)"
        );
        assert_eq!(another.hint.as_deref(), Some(ANOTHER_HINT));
        let untold = Lookup {
            this: None,
            ..lookup
        };
        let check = untold.check("x", "found", other.to_str().unwrap());
        assert_eq!(check.state, State::Ok, "nothing to compare with");
    }
}
