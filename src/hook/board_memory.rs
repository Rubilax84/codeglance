//! The files a session keeps of the board in its own folder: what it saw,
//! its name there, the claims it heard of and its repository.

use crate::board::{Board, TURN_WAIT, Turn};
use crate::repo::Root;
use crate::sessions::{session_dir, session_name, subagent_name};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Set on the events of a subagent's tool calls.
pub(super) const AGENT_ID: &str = "agent_id";
/// The repository of the session's directory: `cwd\nroot`.
const PLACE_FILE: &str = "board-place";
/// The session's own name on the board, read from a board answer.
pub(super) const SELF_FILE: &str = "board-self";

/// What one session keeps of the board, and each of its subagents of its
/// own; a failed write only means saying something again.
pub(super) struct Memory {
    dir: PathBuf,
}

impl Memory {
    /// The folder of the session of `event`, or of its subagent when the
    /// event is one's: a subagent reads the board as an agent of its own.
    pub(super) fn of(sessions: &Path, event: &Value) -> Option<Memory> {
        let mut name = session_of(event)?;
        if let Some(agent) = event[AGENT_ID].as_str() {
            name = subagent_name(&name, agent);
        }
        Some(Memory {
            dir: session_dir::of(sessions, &name),
        })
    }

    /// The folder of the session of `event`, a subagent's events counted
    /// as the session's: for what the session and its subagents do as one.
    pub(super) fn of_session(sessions: &Path, event: &Value) -> Option<Memory> {
        Some(Memory {
            dir: session_dir::of(sessions, &session_of(event)?),
        })
    }

    pub(super) fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.dir.join(name)).ok()
    }

    pub(super) fn write(&self, name: &str, text: &str) {
        if session_dir::create_private_dir(&self.dir).is_ok() {
            let _ = crate::atomic::write_private(&self.dir.join(name), text.as_bytes());
        }
    }

    /// Adds one to the number kept in `name`, in the board's own turn
    /// (`Turn`) so two hooks at once lose no count; without the turn
    /// within `TURN_WAIT` it counts all the same.
    pub(super) fn increment(&self, name: &str) {
        if session_dir::create_private_dir(&self.dir).is_err() {
            return;
        }
        let _turn = Turn::take(&self.dir, TURN_WAIT);
        let kept: usize = self
            .read(name)
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or_default();
        self.write(name, &(kept + 1).to_string());
    }

    /// The session's own name on the board, once a board answer told it.
    pub(super) fn own_name(&self) -> Option<String> {
        self.read(SELF_FILE).filter(|name| !name.is_empty())
    }

    pub(super) fn forget(&self, name: &str) {
        let _ = fs::remove_file(self.dir.join(name));
    }

    /// The names of the files that start with `prefix`, the oldest written
    /// first; a temp file another hook is still writing is not one.
    pub(super) fn names_oldest_first(&self, prefix: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut named: Vec<(std::time::SystemTime, String)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let written = entry.metadata().ok()?.modified().ok()?;
                let in_flight = Path::new(&name)
                    .extension()
                    .is_some_and(|ext| ext == crate::atomic::TEMP_EXTENSION);
                (name.starts_with(prefix) && !in_flight).then_some((written, name))
            })
            .collect();
        named.sort();
        named.into_iter().map(|(_, name)| name).collect()
    }

    pub(super) fn append(&self, name: &str, lines: &[String]) {
        let mut text = self.read(name).unwrap_or_default();
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
        self.write(name, &text);
    }

    /// The repository of `cwd`, found once for each directory the session
    /// works in: finding it asks git.
    pub(super) fn root_of(&self, cwd: &str) -> Option<String> {
        if let Some(place) = self.read(PLACE_FILE)
            && let Some((known, root)) = place.split_once('\n')
            && known == cwd
        {
            return Some(root.to_owned());
        }
        let root = Root::find(Path::new(cwd))
            .ok()?
            .dir()
            .to_string_lossy()
            .into_owned();
        self.write(PLACE_FILE, &format!("{cwd}\n{root}"));
        Some(root)
    }
}

/// The session's name, from its transcript.
fn session_of(event: &Value) -> Option<String> {
    Some(session_name(Path::new(event["transcript_path"].as_str()?)))
}

/// The memory of the session (or subagent) of `event`, the board of its
/// directory's repository among `boards`, and that repository; nothing
/// until the board was made.
pub(super) fn board_of(
    sessions: &Path,
    boards: &Path,
    event: &Value,
) -> Option<(Memory, Board, String)> {
    let cwd = event["cwd"].as_str()?;
    let memory = Memory::of(sessions, event)?;
    let root = memory.root_of(cwd)?;
    let board = Board::new(boards, Path::new(&root));
    board.dir().is_dir().then_some((memory, board, root))
}
