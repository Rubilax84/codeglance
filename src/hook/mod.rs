//! Claude Code hooks, one command for all of them: `codeglance hook` reads
//! the event on stdin and answers by its name. `read_guard` sends an agent
//! to the outline instead of reading a long file whole. `roster` tells a session that starts which other sessions of the project work now or worked last, and
//! `same_file` tells one that edited a file that another working now
//! changed it a moment ago. `diff_guard` answers a `git diff`, `git show`
//! or `gh pr diff` that would print a large diff whole with the files it
//! changes. `commit_guard` refuses once a `git commit` that takes changes
//! in what another agent working now claimed on the board. `context_size`
//! nudges a long session on `UserPromptSubmit` to compact or hand off once
//! its context crosses a threshold. `board_news` brings the board to a session
//! without its asking, `board_caller` tells the server which subagent
//! makes a board call, and `board_session` which session it serves.
//! `subagent_start` draws a subagent that starts into the orientation
//! experiment's arms: `orientation` tells it how to look code up and the
//! shape of the repository, or nothing is said. `edit_claim` claims a file on
//! the board before a session first edits it, and releases its claims at
//! `SessionEnd`.

mod agy;
mod board_caller;
mod board_memory;
mod board_news;
mod board_session;
mod board_tool;
mod command_paths;
pub(crate) mod commit_guard;
mod context_size;
pub(crate) mod diff_guard;
mod edit_claim;
mod edit_lines;
mod edits;
mod glob;
mod hatch;
mod orientation;
mod outside_reach;
mod own_claims;
pub mod prompt_context;
mod read_guard;
mod roster;
mod same_file;
mod setting;
mod subagent_start;
mod verdict;

pub use board_caller::BoardCaller;
pub use board_news::BoardNews;
pub use board_session::BoardSession;
pub use commit_guard::CommitGuard;
pub use context_size::ContextSize;
pub use diff_guard::DiffGuard;
pub use edit_claim::EditClaim;
pub use hatch::IGNORED_AFTER;
pub use orientation::{MAX_LINES as ORIENTATION_MAX_LINES, Orientation};
pub use outside_reach::EVERY as OUTSIDE_HINT_EVERY;
pub use read_guard::{
    Boards, LONG_FILE_LINES, MOST_OF_A_FILE_PERCENT, OUTLINE_MAX_LINES, ReadGuard, SCAN_MAX_BYTES,
    TOGETHER_LINES, refusal_output,
};
pub use roster::Roster;
pub use same_file::SameFile;
pub use subagent_start::SubagentStart;
pub use verdict::Verdict;

use crate::board::{self, Board};
use crate::outline::Outliners;
use crate::sessions::sessions_dir;
use outside_reach::OutsideReach;
use serde_json::{Value, json};
use std::time::SystemTime;

const PRE_TOOL_USE: &str = "PreToolUse";
/// The tool both guards read the command line of.
const BASH_TOOL: &str = "Bash";
const POST_COMPACT: &str = "PostCompact";
const SESSION_START: &str = "SessionStart";
const SESSION_END: &str = "SessionEnd";
const SUBAGENT_START: &str = "SubagentStart";
/// Where the orientation of each repository is kept, under the home.
const ORIENTATION_DIR: &str = ".cache/codeglance/orientation";
const USER_PROMPT_SUBMIT: &str = "UserPromptSubmit";
const POST_TOOL_USE: &str = "PostToolUse";

/// The home directory of the agent's shell, where the guards follow a `cd ~`.
pub(crate) use crate::home::home;

/// The hook's answer to `event`, or `None` to let it go as it would.
pub fn answer(event: &Value) -> Option<Value> {
    answer_with_context(event, || None)
}

/// The command supplies optional, time-limited code locations. Keep other
/// notices independent of search availability and skip it during compaction.
pub fn answer_with_context(
    event: &Value,
    context: impl FnOnce() -> Option<String>,
) -> Option<Value> {
    if agy::is_event(event) {
        return agy::answer(event);
    }
    match event["hook_event_name"].as_str()? {
        PRE_TOOL_USE => {
            if let Some(caller) = board_caller() {
                caller.record(event);
            }
            if event["tool_name"]
                .as_str()
                .is_some_and(board_tool::is_board_tool)
            {
                name_session(event);
            }
            guard_verdict(event)
                .or_else(|| {
                    claim_notice_first(
                        || {
                            edit_claim()?
                                .before_edit(event, board::now())
                                .map(Verdict::Note)
                        },
                        || outside_hint(event),
                    )
                })
                .map(|verdict| verdict.output())
        }
        SESSION_END => {
            if let Some(claims) = edit_claim() {
                claims.at_end(event, board::now());
            }
            None
        }
        POST_COMPACT => {
            if let Some(sessions) = sessions_dir() {
                read_guard::forget_outlines(&sessions, event);
            }
            None
        }
        SESSION_START => {
            name_session(event);
            let sessions = sessions_dir().unwrap_or_default();
            read_guard::forget_outlines_at_start(&sessions, event);
            let roster = Roster.context(event, SystemTime::now());
            let board = board_news(&sessions).and_then(|news| news.at_start(event, board::now()));
            joined(SESSION_START, [roster, board])
        }
        SUBAGENT_START => {
            if !setting::switched_on(std::env::var_os(subagent_start::SETTING_ENV).as_deref()) {
                return None;
            }
            let orientation = Orientation::new(home()?.join(ORIENTATION_DIR));
            let start = SubagentStart::new(orientation, sessions_dir());
            joined(SUBAGENT_START, [start.context(event, SystemTime::now())])
        }
        name @ (USER_PROMPT_SUBMIT | POST_TOOL_USE) => {
            if name == USER_PROMPT_SUBMIT {
                name_session(event);
            }
            let sessions = sessions_dir().unwrap_or_default();
            let board = board_news(&sessions).and_then(|news| news.notice(event, board::now()));
            let context_size = (name == USER_PROMPT_SUBMIT)
                .then(|| ContextSize::new(sessions.clone()).notice(event))
                .flatten();
            if name == POST_TOOL_USE {
                read_guard::record_outlines(&sessions, event);
            }
            let same_file = SameFile::new(sessions).notice(event, SystemTime::now());
            prompt_notices(name, board, context_size, same_file, context)
        }
        _ => None,
    }
}

fn prompt_notices(
    name: &str,
    board: Option<String>,
    size: Option<String>,
    same: Option<String>,
    context: impl FnOnce() -> Option<String>,
) -> Option<Value> {
    let locations = if name == USER_PROMPT_SUBMIT && size.is_none() {
        context()
    } else {
        None
    };
    joined(name, [board, size, same, locations])
}

/// Why the `PreToolUse` event should not run, from any guard.
fn guard_refusal(event: &Value) -> Option<String> {
    match guard_verdict(event)? {
        Verdict::Refuse(reason) => Some(reason),
        Verdict::Note(_) => None,
    }
}

/// What the guards make of the `PreToolUse` event: the read guard's
/// refusal, else another guard's, else the read guard's note.
fn guard_verdict(event: &Value) -> Option<Verdict> {
    let read = read_guard().verdict(event);
    if matches!(read, Some(Verdict::Refuse(_))) {
        return read;
    }
    other_refusal(event).map(Verdict::Refuse).or(read)
}

/// The note of an edit claim (someone else holds the file) when there is
/// one, else the hint about a repository outside the reach: a claim
/// notice is never displaced by a hint, and a hint that is not shown is
/// not counted either, as the hint's own call runs only when needed.
fn claim_notice_first(
    claim: impl FnOnce() -> Option<Verdict>,
    hint: impl FnOnce() -> Option<Verdict>,
) -> Option<Verdict> {
    claim().or_else(hint)
}

/// The hint for a call about a repository outside the session's reach.
fn outside_hint(event: &Value) -> Option<Verdict> {
    OutsideReach::new(sessions_dir()?, Outliners::code())
        .notice(event)
        .map(Verdict::Note)
}

/// The read guard, with the board of each repository when there are boards.
fn read_guard() -> ReadGuard {
    let sessions = sessions_dir().unwrap_or_default();
    let guard = ReadGuard::standard().with_sessions(sessions.clone());
    match board_places(&sessions) {
        Some((_, boards)) => guard.with_boards(Boards {
            dir: boards,
            now: board::now(),
        }),
        None => guard,
    }
}

/// Why the `PreToolUse` event should not run, from a guard but the read one.
fn other_refusal(event: &Value) -> Option<String> {
    DiffGuard::standard(sessions_dir()?)
        .refusal(event)
        .or_else(|| {
            let (sessions, boards) = board_places(&sessions_dir()?)?;
            CommitGuard::standard(sessions, boards).refusal(event, board::now())
        })
}

/// The board's news for the sessions in `sessions`, without a home none.
fn board_news(sessions: &std::path::Path) -> Option<BoardNews> {
    let (sessions, boards) = board_places(sessions)?;
    Some(BoardNews::new(sessions, boards))
}

/// The claims of the files a session edits, unless the setting turns
/// them off; without a home none.
fn edit_claim() -> Option<EditClaim> {
    if !setting::switched_on(std::env::var_os(edit_claim::SETTING_ENV).as_deref()) {
        return None;
    }
    let (sessions, boards) = board_places(&sessions_dir().unwrap_or_default())?;
    Some(EditClaim::new(sessions, boards))
}

/// Who makes a board call, kept for the server; without a home nowhere.
fn board_caller() -> Option<BoardCaller> {
    let (sessions, boards) = board_places(&sessions_dir().unwrap_or_default())?;
    Some(BoardCaller::new(sessions, boards))
}

/// The session's id on its server's seat, for the entries the server
/// writes: at the start, at each prompt (the server may have started after
/// the session) and before a board call, so the first claim carries it.
fn name_session(event: &Value) {
    if let Some((sessions, boards)) = board_places(&sessions_dir().unwrap_or_default()) {
        BoardSession::new(sessions, boards).record(event);
    }
}

/// The sessions' folder and the boards' folder, both absolute.
fn board_places(sessions: &std::path::Path) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let boards = Board::boards_dir()?;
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::Path;

    fn note(text: &str) -> Option<Verdict> {
        Some(Verdict::Note(text.to_owned()))
    }

    #[test]
    fn prompt_context_is_additive_and_skipped_on_other_events_and_compaction() {
        let never = || panic!("unexpected search");
        let board = || Some("board".to_owned());
        assert_eq!(
            prompt_notices(POST_TOOL_USE, board(), None, None, never),
            context_output(POST_TOOL_USE, "board").into()
        );
        assert_eq!(
            prompt_notices(
                USER_PROMPT_SUBMIT,
                None,
                Some("compact".into()),
                None,
                never
            ),
            Some(context_output(USER_PROMPT_SUBMIT, "compact"))
        );
        assert_eq!(
            prompt_notices(USER_PROMPT_SUBMIT, board(), None, None, || None),
            joined(USER_PROMPT_SUBMIT, [board(), None, None])
        );
        assert_eq!(
            prompt_notices(USER_PROMPT_SUBMIT, board(), None, None, || Some(
                "code".into()
            )),
            Some(context_output(USER_PROMPT_SUBMIT, "board\n\ncode"))
        );
        assert!(answer_with_context(&json!({"hook_event_name":"Unknown"}), never).is_none());
    }

    #[test]
    fn a_claim_notice_wins_over_a_hint_and_a_hint_alone_is_shown() {
        let asked = Cell::new(false);
        let hint = || {
            asked.set(true);
            note("hint")
        };
        assert_eq!(claim_notice_first(|| note("claim"), hint), note("claim"));
        assert!(!asked.get(), "a hint not shown is not counted");
        assert_eq!(claim_notice_first(|| None, hint), note("hint"));
        assert!(asked.get());
        assert_eq!(claim_notice_first(|| None, || None), None);
        assert_eq!(claim_notice_first(|| note("claim"), || None), note("claim"));
    }

    /// Makes `dir` the top level of a repository as far as a look at the
    /// disk tells, without starting git: a `.git` with a `HEAD`.
    pub fn mark_repository(dir: &Path) {
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }
}
