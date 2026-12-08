//! Which agent of a session made a board call. Claude Code sends the MCP
//! calls of a session's subagents through the session's own server, so the
//! server alone cannot tell them apart. The hook can: Claude Code runs it
//! before each call, sets `agent_id` inside a subagent, and gives the call's
//! id, which the server receives with the call too. The hook leaves word
//! under that id; the server takes it.

use super::store::Board;
use crate::atomic;
use crate::sessions::session_dir::create_private_dir;
use anyhow::{Result, bail};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const CALLERS_DIR: &str = "callers";
/// Word no server took (the call was refused, the server is an older one)
/// goes after this long.
const KEPT: Duration = Duration::from_secs(60 * 60);
const ID_MAX: usize = 128;

pub struct Callers {
    dir: PathBuf,
}

impl Callers {
    pub fn of(board: &Board) -> Callers {
        Callers {
            dir: board.dir().join(CALLERS_DIR),
        }
    }

    /// Leaves word that `agent` makes the call `call`.
    pub fn record(&self, call: &str, agent: &str) -> Result<()> {
        if !is_id(call) || !is_id(agent) {
            bail!("a call and an agent are named by letters, digits, `-` and `_`");
        }
        create_private_dir(&self.dir)?;
        self.forget_old();
        atomic::write_private(&self.dir.join(call), agent.as_bytes())?;
        Ok(())
    }

    /// The agent that made the call `call`, once: the word goes as it is read.
    pub fn take(&self, call: &str) -> Option<String> {
        if !is_id(call) {
            return None;
        }
        let file = self.dir.join(call);
        let agent = fs::read_to_string(&file).ok()?;
        let _ = fs::remove_file(&file);
        is_id(&agent).then_some(agent)
    }

    fn forget_old(&self) {
        let Some(cutoff) = SystemTime::now().checked_sub(KEPT) else {
            return;
        };
        let Ok(words) = fs::read_dir(&self.dir) else {
            return;
        };
        for word in words.flatten() {
            let old = word
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| modified < cutoff);
            if old {
                let _ = fs::remove_file(word.path());
            }
        }
    }
}

/// A name that is a plain file name: no path, nothing hidden, not long.
fn is_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= ID_MAX
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn callers() -> (tempfile::TempDir, Callers) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        let board = Board::new(&dir.path().join("boards"), &root);
        (dir, Callers::of(&board))
    }

    #[test]
    fn word_of_a_call_is_taken_once() {
        let (_dir, callers) = callers();
        callers.record("toolu_01Ab", "a1b2c3").unwrap();
        assert_eq!(callers.take("toolu_01Ab").as_deref(), Some("a1b2c3"));
        assert_eq!(callers.take("toolu_01Ab"), None, "taken already");
        assert_eq!(callers.take("toolu_none"), None, "never left");
    }

    #[test]
    fn only_plain_names_are_left_or_read() {
        let (_dir, callers) = callers();
        for (call, agent) in [
            ("../escape", "a1"),
            ("toolu_1", "../x"),
            ("", "a1"),
            ("toolu_1", ""),
            ("toolu_1", "a b"),
        ] {
            assert!(callers.record(call, agent).is_err(), "{call:?} {agent:?}");
        }
        assert!(callers.record(&"x".repeat(ID_MAX), "a1").is_ok());
        assert!(callers.record(&"x".repeat(ID_MAX + 1), "a1").is_err());
        fs::write(callers.dir.join("planted"), "not an id/").unwrap();
        assert_eq!(callers.take("planted"), None);
        assert_eq!(callers.take("../callers/planted"), None);
    }

    #[test]
    fn word_no_server_took_goes_after_a_while() {
        let (_dir, callers) = callers();
        callers.record("toolu_old", "a1").unwrap();
        let old = SystemTime::now() - KEPT - Duration::from_secs(1);
        fs::File::options()
            .write(true)
            .open(callers.dir.join("toolu_old"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        callers.record("toolu_new", "a2").unwrap();
        assert_eq!(callers.take("toolu_old"), None);
        assert_eq!(callers.take("toolu_new").as_deref(), Some("a2"));
    }
}
