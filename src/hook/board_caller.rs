//! `PreToolUse` of a board tool in a subagent: word, under the call's id,
//! of which subagent makes it. Claude Code serves a session and its
//! subagents through one codeglance server, which takes the word and
//! answers from that subagent's own seat.

use super::board_memory::{AGENT_ID, Memory};
use super::board_tool::is_board_tool;
use crate::board::{Board, Callers};
use serde_json::Value;
use std::path::{Path, PathBuf};

const TOOL_USE_ID: &str = "tool_use_id";

pub struct BoardCaller {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
    /// The folder of every repository's board.
    boards: PathBuf,
}

impl BoardCaller {
    pub fn new(sessions: PathBuf, boards: PathBuf) -> Self {
        BoardCaller { sessions, boards }
    }

    /// Best effort: without the word the call is the session's own, as
    /// with a server or hook of an older codeglance.
    pub fn record(&self, event: &Value) {
        let _ = self.try_record(event);
    }

    fn try_record(&self, event: &Value) -> Option<()> {
        is_board_tool(event["tool_name"].as_str()?).then_some(())?;
        let agent = event[AGENT_ID].as_str()?;
        let call = event[TOOL_USE_ID].as_str()?;
        let memory = Memory::of(&self.sessions, event)?;
        let root = memory.root_of(event["cwd"].as_str()?)?;
        let board = Board::new(&self.boards, Path::new(&root));
        board.dir().is_dir().then_some(())?;
        Callers::of(&board).record(call, agent).ok()
    }
}
