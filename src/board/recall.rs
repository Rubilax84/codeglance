//! Where a reader of the board finds why a seat claimed a file: the
//! conversation of the session named on the line, which envai's recall
//! lists by its id. The board points there only when `envai` is installed,
//! found on `PATH` by looking at the folders, never by running anything.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::OnceLock;

/// The program recall lives in now.
pub const ENVAI: &str = "envai";
const PATH_ENV: &str = "PATH";
/// The line a board view ends its sessions with.
pub const RECALL_HINT: &str = "Why someone claimed a file: envai recall --session <id>";

/// Whether `envai` is on this process's `PATH`; looked up once.
pub fn envai_on_path() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| on_path(ENVAI, std::env::var_os(PATH_ENV).as_deref()))
}

/// Whether a folder of `path` holds `program` as a file this user may run.
pub fn on_path(program: &str, path: Option<&OsStr>) -> bool {
    path.is_some_and(|path| std::env::split_paths(path).any(|dir| runnable(&dir.join(program))))
}

#[cfg(unix)]
fn runnable(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(file)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(file: &Path) -> bool {
    file.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[cfg(unix)]
    #[test]
    fn a_program_is_on_path_when_a_folder_holds_it_runnable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (empty, bin, plain) = (
            dir.path().join("empty"),
            dir.path().join("bin"),
            dir.path().join("plain"),
        );
        for folder in [&empty, &bin, &plain] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let mode = |file: &Path, mode: u32| {
            std::fs::write(file, "").unwrap();
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(&bin.join(ENVAI), 0o755);
        mode(&plain.join(ENVAI), 0o644);
        std::fs::create_dir_all(empty.join("sub").join(ENVAI)).unwrap();
        let path = |dirs: &[&Path]| std::env::join_paths(dirs).unwrap();
        let found = |path: OsString| on_path(ENVAI, Some(&path));
        assert!(found(path(&[&empty, &bin])));
        assert!(!found(path(&[&empty, &plain])), "not runnable");
        assert!(!found(path(&[&empty.join("sub")])), "a folder is not one");
        assert!(!on_path(ENVAI, None), "no PATH");
        assert!(!found(OsString::new()));
    }
}
