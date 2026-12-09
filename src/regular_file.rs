//! Reading a file whose path came from outside - a tool call's input, a
//! claim on the board: only a regular file is opened. Opening a FIFO waits
//! for a writer that never comes and a device never ends, so either would
//! hang the hook reading it.

use rustix::fs::OFlags;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Whether a symlink at the path is read through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links {
    /// A path a person named: a link there is what they mean.
    Follow,
    /// A file of a repository: a link could point anywhere outside it.
    Refuse,
}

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
    match read_capped(path, max, Links::Follow).ok()? {
        Capped::Bytes(bytes) => Some(bytes),
        Capped::Larger(_) => None,
    }
}

/// The bytes of the regular file `path` when it holds at most `max`; its
/// length, without opening it, when it holds more. Anything that is not a
/// regular file is an error and is not read.
pub fn read_capped(path: &Path, max: u64, links: Links) -> io::Result<Capped> {
    let meta = match links {
        Links::Follow => std::fs::metadata(path)?,
        Links::Refuse => std::fs::symlink_metadata(path)?,
    };
    if !meta.is_file() {
        return Err(not_regular());
    }
    if meta.len() > max {
        return Ok(Capped::Larger(meta.len()));
    }
    let mut bytes = Vec::new();
    // `take` bounds a file that grew since the look above.
    open_regular(path, links)?
        .take(max.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok(match bytes.len() as u64 <= max {
        true => Capped::Bytes(bytes),
        false => Capped::Larger(bytes.len() as u64),
    })
}

/// `path` opened when it is a regular file, judged by the opened handle
/// itself: whatever was swapped in since a look at the path is what is
/// checked. It is opened without waiting, so a FIFO put there is refused
/// rather than waited on, and with `Links::Refuse` a symlink put there is
/// not opened at all.
pub fn open_regular(path: &Path, links: Links) -> io::Result<File> {
    let mut flags = OFlags::NONBLOCK;
    if links == Links::Refuse {
        flags |= OFlags::NOFOLLOW;
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)?;
    match file.metadata()?.is_file() {
        true => Ok(file),
        false => Err(not_regular()),
    }
}

fn not_regular() -> io::Error {
    io::Error::other("not a regular file")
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
        assert_eq!(
            read_capped(&file, 4, Links::Follow).unwrap(),
            Capped::Larger(huge)
        );
        assert_eq!(read_regular(&file, 4), None);
        set_mode(&file, 0o000);
        assert_eq!(
            read_capped(&file, 4, Links::Follow).unwrap(),
            Capped::Larger(huge)
        );
        std::fs::write(dir.path().join("small.sql"), b"four").unwrap();
        let small = dir.path().join("small.sql");
        set_mode(&small, 0o000);
        assert!(
            read_capped(&small, 4, Links::Follow).is_err(),
            "within the cap it is opened"
        );
    }

    /// A link at the path is read through only when links are followed;
    /// a file of a repository swapped for one is never opened through it.
    #[test]
    fn a_symlink_is_followed_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.rs");
        std::fs::write(&target, b"four").unwrap();
        let link = dir.path().join("link.rs");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(
            read_capped(&link, 4, Links::Follow).unwrap(),
            Capped::Bytes(b"four".to_vec())
        );
        assert!(read_capped(&link, 4, Links::Refuse).is_err());
        assert!(open_regular(&link, Links::Refuse).is_err(), "not opened");
        assert!(open_regular(&link, Links::Follow).is_ok());
        assert!(open_regular(&target, Links::Refuse).is_ok());
    }

    /// The opened handle is what is judged: a FIFO put where a file was
    /// looked at is refused at once, never waited on, either way.
    #[test]
    fn a_fifo_opened_is_refused_without_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let path = fifo(dir.path(), "pipe.rs");
        for links in [Links::Follow, Links::Refuse] {
            let pipe = path.clone();
            let opened = within_bound(move || open_regular(&pipe, links).is_err());
            assert!(opened, "{links:?}");
        }
    }

    #[test]
    fn a_folder_is_an_error_not_a_length() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_capped(dir.path(), 0, Links::Follow).is_err());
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
