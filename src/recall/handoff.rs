//! The summary a compaction just wrote, handed from the `PostCompact` hook
//! to the `SessionStart` one. Claude Code runs both before it writes the
//! summary to the transcript, so a hook reading the transcript then finds
//! the summary of the compaction before.

use super::session_dir::{self, create_private_dir};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const FILE_NAME: &str = "summary.txt";
#[cfg(unix)]
const PRIVATE_FILE_MODE: u32 = 0o600;

pub struct SummaryHandoff {
    dir: PathBuf,
    file: PathBuf,
}

impl SummaryHandoff {
    /// `None` when `sessions` is relative: without a home directory it
    /// would be wherever the hook happens to run.
    pub fn at(sessions: &Path, session: &str) -> Option<SummaryHandoff> {
        if !sessions.is_absolute() {
            return None;
        }
        let dir = session_dir::of(sessions, session);
        Some(SummaryHandoff {
            file: dir.join(FILE_NAME),
            dir,
        })
    }

    /// Best effort. The summary kept before goes first, so an empty one
    /// leaves none and the start after it never reads an earlier
    /// compaction's; and a new file is never one planted in its place.
    pub fn put(&self, summary: &str) {
        let _ = fs::remove_file(&self.file);
        if summary.trim().is_empty() || create_private_dir(&self.dir).is_err() {
            return;
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, PRIVATE_FILE_MODE);
        if let Ok(mut file) = options.open(&self.file) {
            let _ = file.write_all(summary.as_bytes());
        }
    }

    /// The summary put and not taken yet. Taking removes it: it belongs to
    /// the one start right after its compaction.
    pub fn take(&self) -> Option<String> {
        let summary = fs::read_to_string(&self.file).ok();
        let _ = fs::remove_file(&self.file);
        summary.filter(|summary| !summary.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handoff() -> (tempfile::TempDir, SummaryHandoff) {
        let dir = tempfile::tempdir().unwrap();
        let handoff = SummaryHandoff::at(dir.path(), "4f03e3c1").unwrap();
        (dir, handoff)
    }

    #[test]
    fn a_summary_put_is_taken_once() {
        let (_dir, handoff) = handoff();
        assert_eq!(handoff.take(), None, "nothing put");
        handoff.put("8. Current Work:\n the hook");
        assert_eq!(
            handoff.take().as_deref(),
            Some("8. Current Work:\n the hook")
        );
        assert_eq!(handoff.take(), None, "taken already");
        assert!(!handoff.file.exists());
    }

    #[test]
    fn a_new_summary_replaces_the_old_and_an_empty_one_leaves_none() {
        let (_dir, handoff) = handoff();
        handoff.put("old");
        handoff.put("new");
        assert_eq!(handoff.take().as_deref(), Some("new"));
        handoff.put("old");
        handoff.put(" \n");
        assert!(!handoff.file.exists());
        assert_eq!(handoff.take(), None);
    }

    #[test]
    fn a_blank_file_is_no_summary_and_is_removed() {
        let (_dir, handoff) = handoff();
        fs::create_dir_all(&handoff.dir).unwrap();
        fs::write(&handoff.file, "\n").unwrap();
        assert_eq!(handoff.take(), None);
        assert!(!handoff.file.exists());
    }

    #[test]
    fn a_relative_folder_keeps_nothing() {
        assert!(SummaryHandoff::at(Path::new(""), "s").is_none());
        assert!(SummaryHandoff::at(Path::new(".cache/codeglance/sessions"), "s").is_none());
    }

    #[test]
    fn the_session_name_cannot_leave_the_folder() {
        let (dir, _) = handoff();
        let handoff = SummaryHandoff::at(dir.path(), "../out").unwrap();
        handoff.put("x");
        assert!(dir.path().join("___out").join(FILE_NAME).exists());
        assert!(!dir.path().parent().unwrap().join("out").exists());
    }

    #[cfg(unix)]
    #[test]
    fn only_its_owner_reads_it_and_a_planted_link_is_not_written_through() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, handoff) = handoff();
        handoff.put("x");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&handoff.file), 0o600);
        assert_eq!(mode(&handoff.dir), 0o700);
        let target = dir.path().join("target.txt");
        fs::write(&target, "mine").unwrap();
        fs::remove_file(&handoff.file).unwrap();
        std::os::unix::fs::symlink(&target, &handoff.file).unwrap();
        handoff.put("summary");
        assert_eq!(fs::read_to_string(&target).unwrap(), "mine");
        assert!(!fs::symlink_metadata(&handoff.file).unwrap().is_symlink());
        assert_eq!(handoff.take().as_deref(), Some("summary"));
    }
}
