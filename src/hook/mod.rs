//! Claude Code hooks, one command for all of them: `codeglance hook` reads
//! the event on stdin and answers by its name. `read_guard` sends an agent
//! to the outline instead of reading a long file whole; `grep_guard`
//! answers a grep for where a name is defined with the definitions. After a
//! compaction, in the order Claude Code runs them: `after_compact` says
//! how to search the session, `keep_summary` keeps the new summary, and
//! `put_back`, at the next prompt or tool call, puts back from it what the
//! compaction dropped from the context. `roster` tells a session that
//! starts which other sessions of the project work now or worked last, and
//! `same_file` tells one that edited a file that another working now
//! changed it a moment ago. `diff_guard` answers a `git diff`, `git show`
//! or `gh pr diff` that would print a large diff whole with the files it
//! changes. `reread_guard` refuses reading again a file
//! the context read already and that has not changed. `context_size`
//! nudges a long session on `UserPromptSubmit` to compact or hand off once
//! its context crosses a threshold. `board_news` brings the board to a session
//! without its asking, and `board_caller` tells the server which subagent
//! makes a board call.

mod after_compact;
mod agy;
mod board_caller;
mod board_memory;
mod board_news;
mod board_tool;
mod context_size;
mod diff_guard;
mod edits;
mod envai_recall;
mod glob;
mod grep_guard;
mod hatch;
mod keep_summary;
mod put_back;
mod read_guard;
mod reread_guard;
mod roster;
mod same_file;

pub use after_compact::AfterCompact;
pub use board_caller::BoardCaller;
pub use board_news::BoardNews;
pub use context_size::ContextSize;
pub use diff_guard::DiffGuard;
pub use grep_guard::{GrepGuard, RESEND_LIMIT};
pub use keep_summary::KeepSummary;
pub use put_back::PutBack;
pub use read_guard::{
    LONG_FILE_LINES, MOST_OF_A_FILE_PERCENT, OUTLINE_MAX_LINES, ReadGuard, TOGETHER_LINES,
    refusal_output,
};
pub use reread_guard::RereadGuard;
pub use roster::Roster;
pub use same_file::SameFile;

use crate::board::{self, Board};
use crate::recall::sessions_dir;
use serde_json::{Value, json};
use std::time::SystemTime;

const PRE_TOOL_USE: &str = "PreToolUse";
/// The tool both guards read the command line of.
const BASH_TOOL: &str = "Bash";
/// Where both guards follow a `cd ~` to.
const HOME: &str = "HOME";
const POST_COMPACT: &str = "PostCompact";
const SESSION_START: &str = "SessionStart";
const USER_PROMPT_SUBMIT: &str = "UserPromptSubmit";
const POST_TOOL_USE: &str = "PostToolUse";

/// The home directory of the agent's shell, as both guards follow a `cd ~`.
fn home() -> Option<std::path::PathBuf> {
    std::env::var_os(HOME).map(std::path::PathBuf::from)
}

/// The hook's answer to `event`, or `None` to let it go as it would.
pub fn answer(event: &Value) -> Option<Value> {
    if agy::is_event(event) {
        return agy::answer(event);
    }
    match event["hook_event_name"].as_str()? {
        PRE_TOOL_USE => {
            if let Some(caller) = board_caller() {
                caller.record(event);
            }
            guard_refusal(event).map(|reason| refusal_output(&reason))
        }
        POST_COMPACT => {
            if let Some(sessions) = sessions_dir() {
                RereadGuard::new(sessions).forget(event);
            }
            if !envai_recall::is_registered(event) {
                KeepSummary::new(sessions_dir().unwrap_or_default()).keep(event);
            }
            None
        }
        SESSION_START => {
            let sessions = sessions_dir().unwrap_or_default();
            RereadGuard::new(sessions.clone()).forget_at_start(event);
            let roster = Roster.context(event, SystemTime::now());
            let board = board_news(&sessions).and_then(|news| news.at_start(event, board::now()));
            let after_compact = (!envai_recall::is_registered(event))
                .then(|| AfterCompact::new(sessions).context(event))
                .flatten();
            joined(SESSION_START, [roster, board, after_compact])
        }
        name @ (USER_PROMPT_SUBMIT | POST_TOOL_USE) => {
            let sessions = sessions_dir().unwrap_or_default();
            // settings.json is read only when a put-back is due, not on every tool call.
            let put_back = PutBack::due(event, &sessions)
                .filter(|_| !envai_recall::is_registered(event))
                .and_then(|due| due.context());
            let board = board_news(&sessions).and_then(|news| news.notice(event, board::now()));
            let context_size = (name == USER_PROMPT_SUBMIT)
                .then(|| ContextSize::new(sessions.clone()).notice(event))
                .flatten();
            if name == POST_TOOL_USE {
                RereadGuard::new(sessions.clone()).record(event);
            }
            let same_file = SameFile::new(sessions).notice(event, SystemTime::now());
            joined(name, [put_back, board, context_size, same_file])
        }
        _ => None,
    }
}

/// Why the `PreToolUse` event should not run, from any guard.
fn guard_refusal(event: &Value) -> Option<String> {
    ReadGuard::standard()
        .refusal(event)
        .or_else(|| GrepGuard.refusal(event))
        .or_else(|| DiffGuard::standard(sessions_dir()?).refusal(event))
        .or_else(|| RereadGuard::new(sessions_dir()?).refusal(event))
}

/// The board's news for the sessions in `sessions`, without a home none.
fn board_news(sessions: &std::path::Path) -> Option<BoardNews> {
    let (sessions, boards) = board_places(sessions)?;
    Some(BoardNews::new(sessions, boards))
}

/// Who makes a board call, kept for the server; without a home nowhere.
fn board_caller() -> Option<BoardCaller> {
    let (sessions, boards) = board_places(&sessions_dir().unwrap_or_default())?;
    Some(BoardCaller::new(sessions, boards))
}

/// The sessions' folder and the boards' folder, both absolute.
fn board_places(sessions: &std::path::Path) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let boards = Board::boards_dir().filter(|boards| boards.is_absolute())?;
    sessions
        .is_absolute()
        .then(|| (sessions.to_path_buf(), boards))
}

/// The texts there are, one context, or `None` with none.
fn joined<const N: usize>(event: &str, texts: [Option<String>; N]) -> Option<Value> {
    let texts: Vec<String> = texts.into_iter().flatten().collect();
    (!texts.is_empty()).then(|| context_output(event, &texts.join("\n\n")))
}

/// The hook's answer on stdout that adds `text` to the context.
pub fn context_output(event: &str, text: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": event,
            "additionalContext": text,
        }
    })
}
