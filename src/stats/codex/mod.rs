//! Codex's sessions: one rollout a session, each line a record, read into
//! the same `Session` Claude Code's transcripts are, so the report counts
//! both alike. A rollout keeps no subagents apart and no cache writes, so
//! a Codex session has none to show rather than zero. Only counts and the
//! session's id leave a rollout: a path in it is never opened, so the
//! calls of `codeglance recall` it made are told from development by
//! their `--transcript` alone, never by the folder they ran in.

mod record;
mod usage;

use super::ledger::Ledger;
use super::{Agent, Arms, Counts, Session, Window, classify, development, window};
use crate::sessions::codex::Meta;
use record::Record;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

const DATE_CHARS: usize = 10;
/// A line counts only if it holds one of these; the rest (assistant messages,
/// reasoning, the instructions) are not parsed.
const MARKS: &[&str] = &[
    "\"session_meta\"",
    "\"user\"",
    "\"user_message\"",
    "\"task_started\"",
    "\"task_complete\"",
    "\"turn_aborted\"",
    "\"function_call",
    "\"local_shell_call\"",
    "\"custom_tool_call",
    "\"item_completed\"",
    "\"token_count\"",
];
/// No folder: a recall is never judged by where a rollout says it ran.
const NO_CWD: &str = "";

/// The sessions of the rollouts at `paths` in `window`, in their order.
pub fn sessions(paths: &[PathBuf], window: Window) -> Vec<Session> {
    paths
        .iter()
        .filter_map(|path| session(path, window))
        .collect()
}

/// The entries of the rollout at `path` written in `window`; a file that
/// is no rollout (a link, or no `session_meta` line) is no session, nor is
/// one with nothing in the window.
fn session(path: &Path, window: Window) -> Option<Session> {
    let is_file = std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file());
    if !is_file || !crate::sessions::codex::is_rollout(path) {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut reader = Reader::new(window);
    // Read as bytes: a line that is not UTF-8 is skipped alone.
    for bytes in BufReader::new(file).split(b'\n').map_while(Result::ok) {
        let Ok(line) = std::str::from_utf8(&bytes) else {
            continue;
        };
        if !MARKS.iter().any(|mark| line.contains(mark)) {
            continue;
        }
        if let Ok(event) = serde_json::from_str::<Value>(line) {
            reader.read(&event);
        }
    }
    reader.session(path)
}

/// One rollout read line by line.
struct Reader {
    cut: window::Cut,
    meta: Option<Meta>,
    counts: Counts,
    /// What entries before the window add to, dropped.
    dropped: Counts,
    ledger: Ledger,
    usage: usage::Usage,
    development: development::Development,
    turns: usize,
    date: String,
}

impl Reader {
    fn new(window: Window) -> Self {
        Reader {
            cut: window::Cut::new(window),
            meta: None,
            counts: Counts::default(),
            dropped: Counts::default(),
            ledger: Ledger::default(),
            usage: usage::Usage::default(),
            development: development::Development::default(),
            turns: 0,
            date: String::new(),
        }
    }

    fn read(&mut self, event: &Value) {
        if self.meta.is_none() {
            self.meta = Meta::of(event);
        }
        let counted = self.cut.admits(event);
        let counts = match counted {
            true => &mut self.counts,
            false => &mut self.dropped,
        };
        let record = record::of(event);
        let payload = &event["payload"];
        let boundary = matches!(
            payload["type"].as_str(),
            Some("user_message" | "task_started" | "turn_aborted" | "task_complete")
        ) || (payload["type"] == "message" && payload["role"] == "user");
        // Script items have completion times only. They may have run in parallel.
        self.ledger.event(
            event,
            counted && !boundary && !matches!(record, Record::Done { .. }),
        );
        match record {
            Record::Call { id, name, input } => {
                let made = count_call(
                    &mut self.development,
                    &mut self.ledger,
                    counts,
                    &id,
                    &name,
                    &input,
                );
                if made && counted {
                    dated(event, &mut self.date);
                }
            }
            Record::Done {
                id,
                name,
                input,
                bytes,
            } => {
                if count_call(
                    &mut self.development,
                    &mut self.ledger,
                    counts,
                    &id,
                    &name,
                    &input,
                ) {
                    self.ledger.answer(&id, bytes, counts);
                    if counted {
                        dated(event, &mut self.date);
                    }
                }
            }
            Record::Answer { id, bytes } => {
                self.ledger.answer(&id, bytes, counts);
            }
            Record::Usage(info) => {
                if self.usage.on_count(&info, &mut counts.cost) {
                    self.turns += usize::from(counted);
                }
            }
            Record::Nothing => {}
        }
    }

    fn session(mut self, path: &Path) -> Option<Session> {
        let meta = self.meta?;
        if !self.cut.counts_transcript() {
            return None;
        }
        self.counts.breakdown.record_transcript(false, self.turns);
        let name = match record::is_session_id(&meta.id) {
            true => meta.id,
            false => crate::sessions::session_name(path),
        };
        Some(Session {
            name,
            agent: Agent::Codex,
            date: self.date,
            counted_from: self.cut.counted_from(),
            subagents: None,
            counts: self.counts,
            arms: Arms::default(),
        })
    }
}

/// Counts the call `name` with `input` and keeps it under `id` for its
/// answer, unless it is a recall made while developing it; whether it was
/// counted.
fn count_call(
    development: &mut development::Development,
    ledger: &mut Ledger,
    counts: &mut Counts,
    id: &str,
    name: &str,
    input: &Value,
) -> bool {
    let call = classify(name, input);
    if development.is_development(&call, input, NO_CWD) {
        return false;
    }
    ledger.ask(Some(id), name, input, &call, counts);
    counts.add_input(call, input);
    true
}

/// `date` moved on to the day of `event`, when that is later.
fn dated(event: &Value, date: &mut String) {
    let at: String = event["timestamp"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(DATE_CHARS)
        .collect();
    if at > *date {
        *date = at;
    }
}
