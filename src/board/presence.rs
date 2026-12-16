//! Who is at the board now: each process that serves an agent marks itself
//! while it runs, so an agent is seen whatever tool it is, without doing
//! anything. A process that ended without leaving is found dead and its
//! mark removed by whoever looks next.

use super::session::plain_or_none;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// The agent as the board names it.
    pub by: String,
    pub pid: u32,
    /// Microseconds since 1970.
    pub since: u64,
    /// The process that started it: the agent itself, whose hooks know
    /// their own seat by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u32>,
    /// The agent's session as its client names it: set by the agent's hook
    /// (`Marks::name_session`), or by the server from a call that names it
    /// (Codex's `sessionId`, `Marks::name_session_of`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "plain_or_none"
    )]
    pub session: Option<String>,
    /// Whether the server touches this mark at each call (`Marks::touch`),
    /// which a mark of 0.11 and after says and an older server's does not:
    /// only a touched mark's age shows its holder gone silent (`lapse`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub touched: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Removes its mark when the process leaves the board.
pub struct MarkGuard {
    file: PathBuf,
}

impl MarkGuard {
    pub(super) fn new(file: PathBuf) -> Self {
        MarkGuard { file }
    }
}

impl Drop for MarkGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

/// Whether the process `pid` runs: asked of the system with no signal
/// sent. Pid 0 is never one (it would mean the caller's own group), and a
/// process of another user that cannot be signalled still runs.
#[cfg(unix)]
pub fn alive(pid: u32) -> bool {
    let Some(pid) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return false;
    };
    match rustix::process::test_kill_process(pid) {
        Ok(()) => true,
        Err(error) => error == rustix::io::Errno::PERM,
    }
}

#[cfg(not(unix))]
pub fn alive(_pid: u32) -> bool {
    true
}

/// The process that started this one, when the system says.
#[cfg(unix)]
pub fn parent() -> Option<u32> {
    rustix::process::getppid().map(|pid| pid.as_raw_nonzero().get() as u32)
}

#[cfg(not(unix))]
pub fn parent() -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_of_an_old_server_is_read_as_not_touched_and_a_touched_one_says_so() {
        let old: Mark = serde_json::from_str(r#"{"by":"codex 1","pid":7,"since":3}"#).unwrap();
        assert!(!old.touched);
        assert!(!serde_json::to_string(&old).unwrap().contains("touched"));
        let new = Mark {
            touched: true,
            ..old
        };
        let text = serde_json::to_string(&new).unwrap();
        assert!(text.contains(r#""touched":true"#), "{text}");
        assert_eq!(serde_json::from_str::<Mark>(&text).unwrap(), new);
    }

    #[test]
    fn a_running_process_is_alive_and_no_pid_or_a_gone_one_is_not() {
        assert!(alive(std::process::id()));
        assert!(alive(1), "another user's process counts too");
        assert!(!alive(0));
        assert!(!alive(u32::MAX), "not a pid this system has");
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(!alive(pid), "it ended and was reaped");
    }
}
