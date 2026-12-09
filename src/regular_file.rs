//! Reading a file whose path came from outside - a tool call's input, a
//! claim on the board: only a regular file is opened. Opening a FIFO waits
//! for a writer that never comes and a device never ends, so either would
//! hang the hook reading it.

use std::io::{self, Read};
use std::path::Path;

/// What a capped read of a regular file found.
#[derive(Debug, PartialEq, Eq)]
pub enum Capped {
    Bytes(Vec<u8>),
    /// Past the cap, with its length: told by its metadata, never read.
    Larger(u64),
}

/// The bytes of `path` when it is a regular file of at most `max` bytes;
/// `None` for anything else, or when it cannot be read.
pub fn read_regular(path: &Path, max: u64) -> Option<Vec<u8>> {
    match read_capped(path, max).ok()? {
        Capped::Bytes(bytes) => Some(bytes),
        Capped::Larger(_) => None,
    }
}

/// The bytes of the regular file `path` when it holds at most `max`; its
/// length, without opening it, when it holds more. Anything that is not a
/// regular file is an error and is not opened.
pub fn read_capped(path: &Path, max: u64) -> io::Result<Capped> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    if meta.len() > max {
        return Ok(Capped::Larger(meta.len()));
    }
    let mut bytes = Vec::new();
    // `take` bounds a file that grew since the look above.
    std::fs::File::open(path)?
        .take(max.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok(match bytes.len() as u64 <= max {
        true => Capped::Bytes(bytes),
        false => Capped::Larger(bytes.len() as u64),
    })
}

/// `read_regular` as text; `None` as well for bytes that are not UTF-8.
pub fn read_regular_text(path: &Path, max: u64) -> Option<String> {
    String::from_utf8(read_regular(path, max)?).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    /// Long enough for any read that does not hang.
    pub(crate) const HANG_BOUND: Duration = Duration::from_secs(10);

    /// A FIFO at `dir/name`, made by `mkfifo`.
    pub(crate) fn fifo(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let made = Command::new("mkfifo").arg(&path).status().unwrap();
        assert!(made.success(), "mkfifo failed");
        path
    }

    /// What `run` returns, or a failure when it takes past `HANG_BOUND`.
    pub(crate) fn within_bound<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(run());
        });
        receiver
            .recv_timeout(HANG_BOUND)
            .expect("the read hung on a path that is not a regular file")
    }

    #[test]
    fn a_fifo_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = fifo(dir.path(), "pipe.rs");
        assert_eq!(within_bound(move || read_regular(&path, u64::MAX)), None);
    }

    #[test]
    fn a_regular_file_up_to_the_cap_is_read_past_it_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.rs");
        std::fs::write(&file, b"four").unwrap();
        assert_eq!(read_regular(&file, 4), Some(b"four".to_vec()));
        assert_eq!(read_regular(&file, 3), None);
    }

    /// A sparse file far larger than memory: only its length is looked at,
    /// and a file that cannot be opened at all proves it is never opened.
    #[test]
    fn past_the_cap_only_the_length_is_told_and_the_file_is_never_opened() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("dump.sql");
        let huge = 1 << 40;
        std::fs::File::create(&file).unwrap().set_len(huge).unwrap();
        assert_eq!(read_capped(&file, 4).unwrap(), Capped::Larger(huge));
        assert_eq!(read_regular(&file, 4), None);
        set_mode(&file, 0o000);
        assert_eq!(read_capped(&file, 4).unwrap(), Capped::Larger(huge));
        std::fs::write(dir.path().join("small.sql"), b"four").unwrap();
        let small = dir.path().join("small.sql");
        set_mode(&small, 0o000);
        assert!(
            read_capped(&small, 4).is_err(),
            "within the cap it is opened"
        );
    }

    #[test]
    fn a_folder_is_an_error_not_a_length() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_capped(dir.path(), 0).is_err());
    }

    pub(crate) fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_folder_or_a_missing_path_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_regular(dir.path(), u64::MAX), None);
        assert_eq!(read_regular(&dir.path().join("gone.rs"), u64::MAX), None);
    }

    #[test]
    fn text_is_utf8_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.rs");
        std::fs::write(&file, b"fn a() {}").unwrap();
        assert_eq!(read_regular_text(&file, 64).as_deref(), Some("fn a() {}"));
        std::fs::write(&file, [0xff, 0xfe]).unwrap();
        assert_eq!(read_regular_text(&file, 64), None);
    }
}
