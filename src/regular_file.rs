//! Reading a file whose path came from outside - a tool call's input, a
//! claim on the board: only a regular file is opened. Opening a FIFO waits
//! for a writer that never comes and a device never ends, so either would
//! hang the hook reading it.

use std::io::Read;
use std::path::Path;

/// The bytes of `path` when it is a regular file of at most `max` bytes;
/// `None` for anything else, or when it cannot be read.
pub fn read_regular(path: &Path, max: u64) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max {
        return None;
    }
    let mut bytes = Vec::new();
    // `take` bounds a file that grew since the look above.
    std::fs::File::open(path)
        .ok()?
        .take(max.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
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
