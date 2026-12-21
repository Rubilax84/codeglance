//! Processes take turns at something they share: whoever holds the
//! exclusive lock on its lock file has the turn. The lock is the operating
//! system's (`flock` on Unix), so it goes with the process that held it,
//! however that ended: no lock is ever left behind stale.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// How long a process sleeps between two tries.
const RETRY: Duration = Duration::from_millis(1);

/// A turn at what the lock file stands for, until it is dropped.
pub struct Turn {
    _lock: File,
}

impl Turn {
    /// The turn `file` stands for, waited for up to `wait`; `None` when it
    /// did not come by then or the lock file cannot be opened.
    pub fn take(file: &Path, wait: Duration) -> Option<Turn> {
        let lock = open(file)?;
        let deadline = Instant::now() + wait;
        loop {
            match lock.try_lock() {
                Ok(()) => return Some(Turn { _lock: lock }),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => sleep(RETRY),
                Err(_) => return None,
            }
        }
    }
}

/// The lock file, readable by its owner only.
fn open(file: &Path) -> Option<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, crate::atomic::PRIVATE_FILE_MODE);
    options.open(file).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK_FILE: &str = "some.lock";
    const TURN_WAIT: Duration = Duration::from_secs(2);

    #[test]
    fn one_writer_at_a_time_and_the_next_once_it_is_done() {
        let dir = tempfile::tempdir().unwrap();
        let first = Turn::take(&dir.path().join(LOCK_FILE), TURN_WAIT).expect("a free turn");
        assert!(
            Turn::take(&dir.path().join(LOCK_FILE), Duration::from_millis(20)).is_none(),
            "taken"
        );
        drop(first);
        // Not at once: a process another test spawns may hold a copy of
        // the lock's file between its fork and its exec.
        assert!(
            Turn::take(&dir.path().join(LOCK_FILE), TURN_WAIT).is_some(),
            "free again"
        );
    }

    #[test]
    fn a_writer_waits_for_a_turn_given_back_within_the_wait() {
        let dir = tempfile::tempdir().unwrap();
        let first = Turn::take(&dir.path().join(LOCK_FILE), TURN_WAIT).unwrap();
        let released = std::thread::spawn(move || {
            sleep(Duration::from_millis(30));
            drop(first);
        });
        assert!(Turn::take(&dir.path().join(LOCK_FILE), TURN_WAIT).is_some());
        released.join().unwrap();
    }

    #[test]
    fn no_turn_where_the_lock_file_cannot_be_made() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Turn::take(&dir.path().join("missing").join(LOCK_FILE), TURN_WAIT).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn the_lock_file_is_readable_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let _turn = Turn::take(&dir.path().join(LOCK_FILE), TURN_WAIT).unwrap();
        let mode = std::fs::metadata(dir.path().join(LOCK_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
