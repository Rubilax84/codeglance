//! The seats one MCP server holds: the session's own, and one for each of
//! its subagents that used the board, which Claude Code serves through the
//! same process. Each reads the others' notes and hears of their claims on
//! the files it claims, as it would of any other agent's.

use super::callers::Callers;
use super::seat::Seat;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub struct Seats {
    main: Arc<Seat>,
    helpers: Mutex<HashMap<String, Arc<Seat>>>,
    callers: Callers,
}

impl Seats {
    pub fn new(main: Seat, callers: Callers) -> Seats {
        Seats {
            main: Arc::new(main),
            helpers: Mutex::new(HashMap::new()),
            callers,
        }
    }

    /// The session's own seat.
    pub fn main(&self) -> &Seat {
        &self.main
    }

    /// The seat of the agent that made the call `call`: the session's own
    /// when no word of a subagent was left for it.
    pub fn of(&self, call: Option<&str>) -> Arc<Seat> {
        let Some(agent) = call.and_then(|call| self.callers.take(call)) else {
            return Arc::clone(&self.main);
        };
        let mut helpers = self.helpers.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(
            helpers
                .entry(agent)
                .or_insert_with_key(|agent| Arc::new(self.main.helper(agent))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;
    use std::path::PathBuf;

    const MIN: u64 = 60_000_000;

    fn seats() -> (tempfile::TempDir, Seats, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let board = Board::new(&dir.path().join("boards"), &root);
        let main = Seat::served(board.clone(), root.clone(), std::process::id());
        main.sit("claude-code", MIN).unwrap();
        (dir, Seats::new(main, Callers::of(&board)), root)
    }

    fn word(seats: &Seats, call: &str, agent: &str) {
        seats.callers.record(call, agent).unwrap();
    }

    #[test]
    fn a_call_without_word_is_the_sessions_own() {
        let (_dir, seats, _) = seats();
        let pid = std::process::id();
        assert_eq!(seats.of(None).name(), format!("claude-code {pid}"));
        assert_eq!(
            seats.of(Some("toolu_1")).name(),
            format!("claude-code {pid}")
        );
        assert_eq!(seats.main().name(), format!("claude-code {pid}"));
    }

    #[test]
    fn each_subagent_sits_under_a_name_of_its_own_and_keeps_it() {
        let (_dir, seats, _) = seats();
        let pid = std::process::id();
        word(&seats, "toolu_1", "a1b2c3d4e5f6");
        let helper = seats.of(Some("toolu_1"));
        assert_eq!(helper.name(), format!("claude-code {pid} / a1b2c3d4"));
        word(&seats, "toolu_2", "a1b2c3d4e5f6");
        assert!(
            Arc::ptr_eq(&helper, &seats.of(Some("toolu_2"))),
            "the same seat"
        );
        word(&seats, "toolu_3", "ffff0000");
        assert_eq!(
            seats.of(Some("toolu_3")).name(),
            format!("claude-code {pid} / ffff0000")
        );
    }

    #[test]
    fn a_session_and_its_subagent_hear_of_each_other_on_the_board() {
        let (_dir, seats, root) = seats();
        let file = root.join("src/a.rs").to_string_lossy().into_owned();
        seats
            .main()
            .claims()
            .claim(std::slice::from_ref(&file), "parent edits", None, 2 * MIN)
            .unwrap();
        seats
            .main()
            .note("for the helper: keep the lock", 2 * MIN)
            .unwrap();
        word(&seats, "toolu_1", "a1b2c3d4");
        let helper = seats.of(Some("toolu_1"));
        let looked = helper.look(3 * MIN);
        assert!(looked.contains("keep the lock"), "{looked}");
        let claimed = helper
            .claims()
            .claim(&[file], "helper edits", None, 4 * MIN)
            .unwrap();
        assert!(claimed.contains("src/a.rs is claimed by"), "{claimed}");
        helper.note("done with a.rs", 5 * MIN).unwrap();
        let parent = seats.main().look(6 * MIN);
        assert!(parent.contains("done with a.rs"), "{parent}");
        helper.claims().release(&[], 7 * MIN).unwrap();
        let parent = seats.main().look(8 * MIN);
        assert!(
            parent.contains("parent edits"),
            "the parent's claim holds: {parent}"
        );
        assert!(!parent.contains("helper edits"), "{parent}");
    }
}
