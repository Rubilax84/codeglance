//! Who makes a call, as the board knows the claims that are its own: its
//! name on the board, or its session. The commit guard sets those claims
//! aside; the read guard lets a whole read of a file they hold run.

use super::board_memory::Memory;
use crate::board::{Board, Entry, alive, open_claims, session_id};
use serde_json::Value;
use std::path::Path;

const SESSION_ID: &str = "session_id";

pub(super) struct Own {
    pub(super) name: Option<String>,
    pub(super) session: Option<String>,
}

impl Own {
    /// The caller of `event`: its name once a board answer told it, and
    /// its session when the event names a plain one.
    pub(super) fn of(memory: &Memory, event: &Value) -> Own {
        Own {
            name: memory.own_name(),
            session: event[SESSION_ID].as_str().and_then(session_id),
        }
    }

    pub(super) fn holds(&self, claim: &Entry) -> bool {
        self.name.as_deref() == Some(claim.by.as_str())
            || (self.session.is_some() && claim.session == self.session)
    }
}

/// The claims open at `now` on the board of the repository at `root`,
/// among the boards in `boards`; none without a board.
pub(super) fn open_on(boards: &Path, root: &Path, now: u64) -> Vec<Entry> {
    let board = Board::new(boards, root);
    if !board.dir().is_dir() {
        return Vec::new();
    }
    open_claims(&board.entries(), now, alive)
}
