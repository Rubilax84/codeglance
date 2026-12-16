//! The `present/` folder of a board: one mark a running server, named by
//! its process, read by whoever looks and removed once the process is gone.
//! A server's hook, which knows the agent's session, names it on the mark
//! of the server the agent started.

use super::presence::{Mark, MarkGuard, alive};
use crate::atomic::write_private;
use crate::sessions::session_dir::create_private_dir;
use anyhow::Result;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const PRESENT_DIR: &str = "present";

pub struct Marks {
    dir: PathBuf,
}

impl Marks {
    /// The marks of the board in `board`.
    pub fn of(board: &Path) -> Marks {
        Marks {
            dir: board.join(PRESENT_DIR),
        }
    }

    /// Writes `mark` until the guard goes.
    pub(super) fn write(&self, mark: &Mark) -> Result<MarkGuard> {
        create_private_dir(&self.dir)?;
        let file = self.file(mark.pid);
        write_private(&file, serde_json::to_string(mark)?.as_bytes())?;
        Ok(MarkGuard::new(file))
    }

    /// The processes at the board that still run, the longest there first;
    /// the marks of those that ended without leaving are removed.
    pub fn present(&self) -> Vec<Mark> {
        self.called().into_iter().map(|(mark, _)| mark).collect()
    }

    /// `present`, each with when its server was last called, in the
    /// board's microseconds, as its mark's modification time says (0 when
    /// the file system does not).
    pub fn called(&self) -> Vec<(Mark, u64)> {
        let Ok(files) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut marks: Vec<(Mark, u64)> = files
            .flatten()
            .filter_map(|file| {
                let mark = read(&file.path())?;
                match alive(mark.pid) {
                    true => Some((mark, modified(&file.path()))),
                    false => {
                        let _ = fs::remove_file(file.path());
                        None
                    }
                }
            })
            .collect();
        marks.sort_by_key(|(mark, _)| mark.since);
        marks
    }

    /// Whether `name` is the seat of a server at the board now, or of a
    /// subagent it serves: a name the command line may not take.
    pub fn is_running_seat(&self, name: &str) -> bool {
        self.present().iter().any(|mark| {
            name.strip_prefix(mark.by.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(" / "))
        })
    }

    /// Notes that the server `pid` was called just now, on its mark's
    /// modification time: the board's sign that the session is not gone
    /// silent (`lapse`). Nothing when it has no mark here.
    pub fn touch(&self, pid: u32) {
        let file = self.file(pid);
        let _ = fs::OpenOptions::new()
            .write(true)
            .open(file)
            .and_then(|mark| mark.set_modified(SystemTime::now()));
    }

    /// The process that started the server `pid`, as its mark says: the
    /// agent it serves.
    pub fn parent_of(&self, pid: u32) -> Option<u32> {
        read(&self.file(pid))?.parent
    }

    /// The session named on the mark of the process `pid`: one small read.
    pub fn session_of(&self, pid: u32) -> Option<String> {
        read(&self.file(pid))?.session
    }

    /// Names `session` on the marks of the servers the process `parent`
    /// started (an agent's own, as its hook knows it by its parent);
    /// how many marks changed. A mark that names it already is not written.
    pub fn name_session(&self, parent: u32, session: &str) -> usize {
        self.present()
            .into_iter()
            .filter(|mark| mark.parent == Some(parent))
            .filter(|mark| self.write_session(mark.clone(), session))
            .count()
    }

    /// Names `session` on the mark of the process `pid` itself, for a
    /// client that tells the server its session in each call; whether the
    /// mark changed (not when there is none, or it names it already).
    pub fn name_session_of(&self, pid: u32, session: &str) -> bool {
        read(&self.file(pid)).is_some_and(|mark| self.write_session(mark, session))
    }

    /// Writes `session` on `mark` unless it names it already; whether it
    /// was written.
    fn write_session(&self, mark: Mark, session: &str) -> bool {
        if mark.session.as_deref() == Some(session) {
            return false;
        }
        let named = Mark {
            session: Some(session.to_owned()),
            ..mark
        };
        serde_json::to_string(&named)
            .ok()
            .and_then(|line| write_private(&self.file(named.pid), line.as_bytes()).ok())
            .is_some()
    }

    fn file(&self, pid: u32) -> PathBuf {
        self.dir.join(pid.to_string())
    }
}

/// When `file` was last written, in microseconds since 1970.
fn modified(file: &Path) -> u64 {
    fs::metadata(file)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_micros() as u64)
}

/// The mark in `file`, if it is one.
fn read(file: &Path) -> Option<Mark> {
    serde_json::from_str(&fs::read_to_string(file).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::parent;

    const SESSION: &str = "0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f";

    fn mark(pid: u32, parent: Option<u32>) -> Mark {
        Mark {
            by: format!("claude-code {pid}"),
            pid,
            since: 1,
            parent,
            session: None,
            touched: true,
        }
    }

    #[test]
    fn a_session_goes_on_the_mark_of_one_process_when_the_call_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let marks = Marks::of(dir.path());
        let own = std::process::id();
        let _mine = marks.write(&mark(own, None)).unwrap();
        let _theirs = marks.write(&mark(1, None)).unwrap();
        assert!(marks.name_session_of(own, SESSION));
        assert_eq!(marks.session_of(own).as_deref(), Some(SESSION));
        assert_eq!(marks.session_of(1), None, "another process");
        assert!(!marks.name_session_of(own, SESSION), "named already");
        assert!(marks.name_session_of(own, "a1b2c3d4e5"), "a new session");
        assert!(!marks.name_session_of(99, SESSION), "no such mark");
    }

    #[test]
    fn a_session_goes_on_the_marks_of_the_servers_one_agent_started_only() {
        let dir = tempfile::tempdir().unwrap();
        let marks = Marks::of(dir.path());
        let own = std::process::id();
        let agent = parent().unwrap();
        let _mine = marks.write(&mark(own, Some(agent))).unwrap();
        let other = mark(1, Some(agent + 1));
        let _theirs = marks.write(&other).unwrap();
        assert_eq!(marks.session_of(own), None, "none before the hook");
        assert_eq!(marks.name_session(agent, SESSION), 1);
        assert_eq!(marks.session_of(own).as_deref(), Some(SESSION));
        assert_eq!(marks.session_of(1), None, "another agent's server");
        assert_eq!(marks.name_session(agent, SESSION), 0, "named already");
        assert_eq!(marks.name_session(agent, "a1b2c3d4e5"), 1, "a new session");
        assert_eq!(marks.session_of(own).as_deref(), Some("a1b2c3d4e5"));
        assert_eq!(marks.session_of(99), None, "no such mark");
        let mut present: Vec<(u32, Option<u32>)> = marks
            .present()
            .into_iter()
            .map(|mark| (mark.pid, mark.parent))
            .collect();
        present.sort();
        assert_eq!(
            present,
            [(1, Some(agent + 1)), (own, Some(agent))],
            "the rest kept"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_named_mark_stays_readable_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let marks = Marks::of(dir.path());
        let own = std::process::id();
        let _mine = marks.write(&mark(own, parent())).unwrap();
        marks.name_session(parent().unwrap(), SESSION);
        let mode = fs::metadata(marks.file(own)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
