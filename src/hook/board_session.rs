//! The session's id on its server's seat. The MCP server speaks to its
//! client over stdio and is never told which session it serves; the hook
//! is, and both were started by the same agent. So the hook names the
//! session on the marks whose `parent` is its own parent, and the server
//! reads it from its own mark when it writes an entry. A subagent's events
//! carry the session's own id, which is the one named: the link is to the
//! conversation that started it all.

use super::board_memory::board_of;
use crate::board::{parent, session_id};
use serde_json::Value;
use std::path::PathBuf;

const SESSION_ID: &str = "session_id";

pub struct BoardSession {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
    /// The folder of every repository's board.
    boards: PathBuf,
}

impl BoardSession {
    pub fn new(sessions: PathBuf, boards: PathBuf) -> Self {
        BoardSession { sessions, boards }
    }

    /// Best effort: without it the seat and its entries name no session.
    pub fn record(&self, event: &Value) {
        let _ = self.named(event, parent());
    }

    /// How many marks of the servers the agent `agent` started now name
    /// the session of `event`; nothing when there is no plain id, no agent
    /// or no board.
    fn named(&self, event: &Value, agent: Option<u32>) -> Option<usize> {
        let session = session_id(event[SESSION_ID].as_str()?)?;
        let agent = agent?;
        let (_, board, _) = board_of(&self.sessions, &self.boards, event)?;
        Some(board.marks().name_session(agent, &session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Board, Callers, Kind, Seat, Seats};
    use serde_json::json;
    use std::fs;

    const SESSION: &str = "0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f";
    const MIN: u64 = 60_000_000;

    struct Place {
        _dir: tempfile::TempDir,
        root: PathBuf,
        board: Board,
        hook: BoardSession,
    }

    impl Place {
        fn new() -> Place {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("repo");
            fs::create_dir_all(&root).unwrap();
            let git = std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(&root)
                .status()
                .unwrap();
            assert!(git.success());
            let root = root.canonicalize().unwrap();
            let boards = dir.path().join("boards");
            let hook = BoardSession::new(dir.path().join("sessions"), boards.clone());
            Place {
                board: Board::new(&boards, &root),
                _dir: dir,
                root,
                hook,
            }
        }

        fn event(&self, name: &str, extra: Value) -> Value {
            let mut event = json!({
                "hook_event_name": name,
                "transcript_path": format!("/p/{SESSION}.jsonl"),
                "session_id": SESSION,
                "cwd": self.root,
            });
            event
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            event
        }

        /// The session's own server, sat at the board: its mark's parent is
        /// this process's, as the hook's is the agent's.
        fn server(&self) -> Seats {
            let seat = Seat::served(self.board.clone(), self.root.clone(), std::process::id());
            seat.sit("claude-code", MIN).unwrap();
            Seats::new(seat, Callers::of(&self.board))
        }

        fn session_on_mark(&self) -> Option<String> {
            self.board.marks().session_of(std::process::id())
        }
    }

    #[test]
    fn the_hook_names_the_session_on_its_agents_server_and_the_server_writes_it() {
        let place = Place::new();
        let seats = place.server();
        assert_eq!(place.session_on_mark(), None, "the server cannot know it");
        let start = place.event("SessionStart", json!({"source": "startup"}));
        place.hook.record(&start);
        assert_eq!(place.session_on_mark().as_deref(), Some(SESSION));
        let file = place.root.join("a.rs").to_string_lossy().into_owned();
        seats
            .main()
            .claims()
            .claim(&[file], "split", None, 2 * MIN)
            .unwrap();
        seats.main().note("done", 3 * MIN).unwrap();
        let entries = place.board.entries();
        assert_eq!(entries.len(), 2);
        assert!(
            entries
                .iter()
                .all(|entry| entry.session.as_deref() == Some(SESSION)),
            "{entries:?}"
        );
        let look = Seat::named(place.board.clone(), place.root.clone(), "other").look(4 * MIN);
        assert!(look.contains("· session 0b7d3c1e"), "{look}");
    }

    #[test]
    fn a_subagents_call_names_the_sessions_own_id_on_the_shared_server() {
        let place = Place::new();
        let seats = place.server();
        let in_subagent = place.event(
            "PreToolUse",
            json!({"agent_id": "a1b2c3d4", "tool_name": "mcp__codeglance__claim",
                "tool_use_id": "toolu_1"}),
        );
        place.hook.record(&in_subagent);
        assert_eq!(place.session_on_mark().as_deref(), Some(SESSION));
        seats
            .main()
            .helper("a1b2c3d4")
            .claims()
            .claim(&["b.rs".into()], "", None, 2 * MIN)
            .unwrap();
        let claim = place.board.entries().pop().unwrap();
        assert_eq!(claim.kind, Kind::Claim);
        assert!(claim.by.ends_with(" / a1b2c3d4"), "{}", claim.by);
        assert_eq!(claim.session.as_deref(), Some(SESSION), "the main session");
    }

    #[test]
    fn no_plain_id_no_agent_or_no_board_names_nothing() {
        let place = Place::new();
        let _seats = place.server();
        let own = parent();
        for odd in [json!("a b"), json!("../x"), json!("x".repeat(65)), json!(7)] {
            let event = place.event("SessionStart", json!({ "session_id": odd }));
            assert_eq!(place.hook.named(&event, own), None, "{odd}");
        }
        let mut bare = place.event("SessionStart", json!({}));
        bare.as_object_mut().unwrap().remove("session_id");
        assert_eq!(place.hook.named(&bare, own), None);
        let start = place.event("SessionStart", json!({}));
        assert_eq!(place.hook.named(&start, None), None, "no parent known");
        assert_eq!(place.session_on_mark(), None);
        let elsewhere = BoardSession::new(
            place._dir.path().join("sessions"),
            place._dir.path().join("no-boards"),
        );
        assert_eq!(elsewhere.named(&start, own), None, "no board made");
        assert_eq!(
            place.hook.named(&start, own.map(|pid| pid + 1)),
            Some(0),
            "another agent's server is not this session's"
        );
        assert_eq!(place.session_on_mark(), None);
        assert_eq!(place.hook.named(&start, own), Some(1));
    }
}
