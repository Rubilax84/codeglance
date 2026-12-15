//! `PreToolUse` of an edit (`Edit`, `MultiEdit`, `Write`, `NotebookEdit`):
//! the file is claimed on the board before the session first changes it,
//! so the board shows what each session is changing without its agent
//! having to remember to claim, and the commit guard and the other agents
//! see it. The edit always goes ahead; when another session holds the file
//! the agent gets one line about it, never a refusal: two agents in one
//! file is sometimes right, and a refusal would stop an agent nobody watches.
//!
//! - The claim is the session's: under its server's seat, with its session,
//!   a subagent's edit included (a session and its subagents are one piece
//!   of work). It ends with that server, after `CLAIM_MINUTES`, or at
//!   `SessionEnd`, which releases it.
//! - One write a file a session: a later edit writes nothing while the
//!   claim has more than half its time left and its server runs, then
//!   renews it.
//! - Only a file of the repository the session works in, as the board
//!   names it; any other, or one the board would not take, is left alone.
//! - Silent where the agent has no server of its own at the board: nothing
//!   lets it use the board's tools, so nothing is written for it.
//! - Off with `CODEGLANCE_CLAIM_ON_EDIT=off` (or `0`, `false`, `no`).
//!
//! The cost of an edit whose claim holds: two small reads in the session's
//! folder, the file's path spelled as the board spells it (a stat or two)
//! and a signal-0 to the server. A first edit or a renewal adds the marks
//! of the board, its entries and one appended line of about 100 bytes.

mod kept;
mod others;
mod reason;

use super::board_memory::Memory;
use super::own_claims::Own;
use crate::board::{
    Board, CLAIM_MINUTES, Entry, MICROS_PER_MINUTE, Mark, claimed, parent, session_id,
};
use crate::neighbours::edited_path;
use kept::{Held, Kept};
use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// The setting that turns the claims off.
pub const SETTING_ENV: &str = "CODEGLANCE_CLAIM_ON_EDIT";
/// The values of the setting that mean off, in any letter case.
const OFF: &[&str] = &["0", "off", "false", "no"];
const SESSION_ID: &str = "session_id";
const GIT_DIR: &str = ".git";
/// What ends a folder's name on the board.
const FOLDER_MARK: char = '/';
/// How long a claim the hook makes holds.
const CLAIM_MICROS: u64 = CLAIM_MINUTES * MICROS_PER_MINUTE;
/// A claim with less than this left is renewed by the next edit.
const RENEW_WHEN_LEFT: u64 = CLAIM_MICROS / 2;

/// Whether the setting, as it is set, leaves the claims on.
pub fn switched_on(setting: Option<&OsStr>) -> bool {
    setting
        .and_then(OsStr::to_str)
        .is_none_or(|value| !OFF.iter().any(|off| value.trim().eq_ignore_ascii_case(off)))
}

pub struct EditClaim {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
    /// The folder of every repository's board.
    boards: PathBuf,
    /// The agent the hook runs for, by its process: the parent of the
    /// servers that are its seat.
    agent: Option<u32>,
}

impl EditClaim {
    pub fn new(sessions: PathBuf, boards: PathBuf) -> Self {
        EditClaim {
            sessions,
            boards,
            agent: parent(),
        }
    }

    /// Claims the file the edit of `event` changes, when the session holds
    /// no claim of it yet or it runs low; the line about another session
    /// holding it, or `None`.
    pub fn before_edit(&self, event: &Value, now: u64) -> Option<String> {
        let file = edited_path(event["tool_name"].as_str()?, &event["tool_input"])?;
        let cwd = event["cwd"].as_str()?;
        let memory = Memory::of_session(&self.sessions, event)?;
        let root = PathBuf::from(memory.root_of(cwd)?);
        let board = Board::new(&self.boards, &root);
        if !board.dir().is_dir() {
            return None;
        }
        let name = served_name(&root, &Path::new(cwd).join(file))?;
        let kept = Kept::new(&memory);
        let top = root.to_str()?.to_owned();
        if kept
            .of(&top, &name)
            .is_some_and(|held| held.holds_at(now + RENEW_WHEN_LEFT))
        {
            return None;
        }
        let session = event[SESSION_ID].as_str().and_then(session_id);
        let seat = seat_of(&board, self.agent)?;
        let entries = board.entries();
        let own = Own {
            name: Some(seat.by.clone()),
            session: session.clone(),
        };
        let told = Memory::of(&self.sessions, event)?;
        let line = others::line(&entries, &name, &own, &told, now);
        let until = now + CLAIM_MICROS;
        let why = reason::of(&memory, event, &root);
        let claim = Entry::claim(
            &seat.by,
            vec![name.clone()],
            &why,
            now,
            until,
            Some(seat.pid),
        )
        .ok()?
        .with_session(session.as_deref());
        board.append(&claim, &root).ok()?;
        kept.put(Held {
            root: top,
            file: name,
            until,
            pid: seat.pid,
            by: seat.by,
        });
        line
    }

    /// `SessionEnd`: releases the claims the hook made for the session,
    /// each on its repository's board; one that cannot be written lapses
    /// with its server or its time.
    pub fn at_end(&self, event: &Value, now: u64) {
        let _ = self.release(event, now);
    }

    fn release(&self, event: &Value, now: u64) -> Option<()> {
        let memory = Memory::of_session(&self.sessions, event)?;
        let kept = Kept::new(&memory);
        let held = kept.all();
        let session = event[SESSION_ID].as_str().and_then(session_id);
        let mut places: Vec<(&str, &str)> = held
            .iter()
            .map(|held| (held.root.as_str(), held.by.as_str()))
            .collect();
        places.sort();
        places.dedup();
        for (root, by) in places {
            let files = held
                .iter()
                .filter(|held| held.root == root && held.by == by)
                .map(|held| held.file.clone())
                .collect();
            let release = Entry::release(by, files, now).with_session(session.as_deref());
            let root = Path::new(root);
            let _ = Board::new(&self.boards, root).append(&release, root);
        }
        kept.forget();
        Some(())
    }
}

/// `file` (absolute) as the board names it, when it is a file of the
/// repository at `root` the board takes: none outside it (written so or
/// through a link), in its `.git`, a folder, or one the board refuses.
fn served_name(root: &Path, file: &Path) -> Option<String> {
    let name = claimed(root, &[file.to_str()?.to_owned()]).ok()?.pop()?;
    let first = Path::new(&name).components().next()?;
    let in_git = first == Component::Normal(OsStr::new(GIT_DIR));
    (!in_git && !name.ends_with(FOLDER_MARK)).then_some(name)
}

/// The mark of the agent's own server at the board: one the agent that
/// runs this hook (its parent, `agent`) started. Without one the agent has
/// no board tools here, and nothing is written for it.
fn seat_of(board: &Board, agent: Option<u32>) -> Option<Mark> {
    let agent = agent?;
    board
        .marks()
        .present()
        .into_iter()
        .find(|mark| mark.parent == Some(agent))
}

#[cfg(test)]
mod tests;
