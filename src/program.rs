//! A program as a shell would find it: by its path, or by its name in the
//! folders of `PATH`. Found by looking at the folders, never by running
//! anything.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Where a command's program is, as a shell would run it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// A file this user may run.
    Runnable(PathBuf),
    /// A file is there, but this user may not run it.
    NotRunnable(PathBuf),
    /// No file of that path, or of that name on `PATH`.
    Missing,
}

/// The program of `command` (a path when it holds a `/`, else a name
/// looked up in `path`): the first runnable file, or the first one that
/// is not, or none.
pub fn locate(command: &str, path: Option<&OsStr>) -> Located {
    if command.is_empty() {
        return Located::Missing;
    }
    if command.contains('/') {
        return of_file(Path::new(command));
    }
    let candidates = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .map(|dir| dir.join(command))
        .map(|file| of_file(&file));
    let mut blocked = None;
    for candidate in candidates {
        match candidate {
            Located::Runnable(_) => return candidate,
            Located::NotRunnable(_) if blocked.is_none() => blocked = Some(candidate),
            _ => {}
        }
    }
    blocked.unwrap_or(Located::Missing)
}

/// Whether a folder of `path` holds `program` as a file this user may run.
pub fn on_path(program: &str, path: Option<&OsStr>) -> bool {
    path.is_some_and(|path| std::env::split_paths(path).any(|dir| runnable(&dir.join(program))))
}

fn of_file(file: &Path) -> Located {
    match (file.is_file(), runnable(file)) {
        (_, true) => Located::Runnable(file.to_path_buf()),
        (true, false) => Located::NotRunnable(file.to_path_buf()),
        (false, false) => Located::Missing,
    }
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::fs::PermissionsExt;

    const NAME: &str = "tool";

    fn with_mode(file: &Path, mode: u32) {
        std::fs::write(file, "").unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Folders `empty`, `bin` (the program runnable) and `plain` (not).
    fn folders(dir: &Path) -> [PathBuf; 3] {
        let folders = ["empty", "bin", "plain"].map(|name| dir.join(name));
        for folder in &folders {
            std::fs::create_dir_all(folder).unwrap();
        }
        with_mode(&folders[1].join(NAME), 0o755);
        with_mode(&folders[2].join(NAME), 0o644);
        std::fs::create_dir_all(folders[0].join("sub").join(NAME)).unwrap();
        folders
    }

    fn joined(dirs: &[&Path]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    #[test]
    fn a_program_is_on_path_when_a_folder_holds_it_runnable() {
        let dir = tempfile::tempdir().unwrap();
        let [empty, bin, plain] = folders(dir.path());
        let found = |path: OsString| on_path(NAME, Some(&path));
        assert!(found(joined(&[&empty, &bin])));
        assert!(!found(joined(&[&empty, &plain])), "not runnable");
        assert!(!found(joined(&[&empty.join("sub")])), "a folder is not one");
        assert!(!on_path(NAME, None), "no PATH");
        assert!(!found(OsString::new()));
    }

    #[test]
    fn a_name_is_located_on_path_the_runnable_file_first() {
        let dir = tempfile::tempdir().unwrap();
        let [empty, bin, plain] = folders(dir.path());
        let at = |dirs: &[&Path]| locate(NAME, Some(&joined(dirs)));
        assert_eq!(at(&[&plain, &bin]), Located::Runnable(bin.join(NAME)));
        assert_eq!(
            at(&[&empty, &plain]),
            Located::NotRunnable(plain.join(NAME))
        );
        assert_eq!(at(&[&empty.join("sub")]), Located::Missing, "a folder");
        assert_eq!(at(&[&empty]), Located::Missing);
        assert_eq!(locate(NAME, None), Located::Missing, "no PATH");
        assert_eq!(locate("", Some(&joined(&[&bin]))), Located::Missing);
    }

    #[test]
    fn a_path_is_located_as_it_is_never_on_path() {
        let dir = tempfile::tempdir().unwrap();
        let [_, bin, plain] = folders(dir.path());
        let path = joined(&[&bin]);
        let at = |file: &Path| locate(file.to_str().unwrap(), Some(&path));
        assert_eq!(at(&bin.join(NAME)), Located::Runnable(bin.join(NAME)));
        assert_eq!(
            at(&plain.join(NAME)),
            Located::NotRunnable(plain.join(NAME))
        );
        assert_eq!(at(&dir.path().join("gone/tool")), Located::Missing);
    }
}
