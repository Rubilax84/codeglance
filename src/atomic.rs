//! Files replaced whole: written beside themselves under a name no other
//! writer uses, then renamed over, so a reader never sees half of one and
//! two writers never write into the same temp file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// What every temp file's name ends in.
pub const TEMP_EXTENSION: &str = "tmp";
/// A file only its owner reads: what the boards and sessions hold came
/// from agents. Modes are set on Unix only.
pub const PRIVATE_FILE_MODE: u32 = 0o600;
/// A file everyone reads and only its owner writes: codeglance refuses to
/// load a grammar others may write.
pub const READABLE_FILE_MODE: u32 = 0o644;

/// Tells apart the temp files of one process's writes.
static WRITES: AtomicUsize = AtomicUsize::new(0);

pub fn write(file: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(file, bytes, None)
}

/// Readable by its owner only.
pub fn write_private(file: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(file, bytes, Some(PRIVATE_FILE_MODE))
}

/// Readable by all, writable by its owner only (the umask may take more away).
pub fn write_readable(file: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(file, bytes, Some(READABLE_FILE_MODE))
}

/// `mode` is what the file is created with; `None` leaves it to the umask.
fn replace(file: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
    let temp = temp_beside(file)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if let Some(mode) = mode {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let replaced = options
        .open(&temp)
        .and_then(|mut written| written.write_all(bytes))
        .and_then(|()| fs::rename(&temp, file));
    if replaced.is_err() {
        let _ = fs::remove_file(&temp);
    }
    replaced
}

/// `<name>.<pid>-<write>.tmp` beside `file`.
fn temp_beside(file: &Path) -> io::Result<PathBuf> {
    let name = file
        .file_name()
        .ok_or_else(|| io::Error::other("a file to write needs a name"))?;
    let write = WRITES.fetch_add(1, Ordering::Relaxed);
    Ok(file.with_file_name(format!(
        "{}.{}-{write}.{TEMP_EXTENSION}",
        name.to_string_lossy(),
        std::process::id()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_file_is_replaced_whole_and_no_temp_file_stays() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("board.jsonl");
        write(&file, b"one").unwrap();
        write_private(&file, b"two").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"two");
        assert_eq!(left_in(dir.path()), ["board.jsonl"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_its_owners_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("seen");
        write_private(&file, b"x").unwrap();
        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, PRIVATE_FILE_MODE);
    }

    #[cfg(unix)]
    #[test]
    fn a_readable_file_is_written_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("grammar");
        write_readable(&file, b"x").unwrap();
        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode & 0o022, 0, "no group or world write: {mode:o}");
        assert_eq!(mode & 0o600, 0o600);
    }

    #[test]
    fn two_writes_never_share_a_temp_file() {
        let file = Path::new("/somewhere/board.jsonl");
        let (first, second) = (temp_beside(file).unwrap(), temp_beside(file).unwrap());
        assert_ne!(first, second);
        assert!(first.to_string_lossy().ends_with(".tmp"));
        assert_eq!(first.parent(), file.parent());
    }

    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("taken");
        fs::create_dir(&file).unwrap();
        assert!(write(&file, b"x").is_err(), "a folder is in the way");
        assert_eq!(left_in(dir.path()), ["taken"]);
        assert!(write(Path::new("/"), b"x").is_err(), "no name to write");
    }
}
