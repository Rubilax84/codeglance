//! Claude Code's sessions: a transcript under a configuration's
//! `projects/`, its subagents' beside it, each entry a line of JSON.

use super::ledger::{Ledger, text_bytes};
use super::window;
use super::{
    Agent, Arms, Call, Counts, Session, Window, changed_cause, classify, cost, development,
    episodes,
};
use crate::transcript;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

const SUBAGENTS_DIR: &str = "subagents";
/// A line holds a call only if it holds this; the rest are not parsed.
const TOOL_USE_MARK: &str = "\"tool_use\"";
/// A line answers a call only if it holds this.
const RESULT_MARK: &str = "\"tool_result\"";
/// A line holds an assistant turn only if it holds this.
const ASSISTANT_MARK: &str = "\"assistant\"";
/// A line holds a user prompt only if it holds this.
const USER_MARK: &str = "\"user\"";
/// A line holds an attachment only if it holds this; only those of the
/// kinds `changed_cause` reads are parsed.
const ATTACHMENT_MARK: &str = "\"attachment\"";
const DATE_CHARS: usize = 10;
/// The calls an agent made; a request log (`api-request-blob`) repeats them.
const ASSISTANT: &str = "assistant";
/// The answers come back in the next user turn.
const USER: &str = "user";
/// What Claude Code adds to a turn beside the prompt.
const ATTACHMENT: &str = "attachment";

/// The sessions of the transcripts at `paths` in `window`, in their order;
/// with `kept`, the sessions' folders, their subagents by arm too.
pub fn sessions(paths: &[PathBuf], window: Window, kept: Option<&Path>) -> Vec<Session> {
    paths
        .iter()
        .filter_map(|path| session(path, window, kept))
        .collect()
}

/// The entries of a session and its subagents written in `window`, the
/// subagents by arm when `kept` holds the sessions' folders. A file that
/// is no transcript is no session, nor is one with nothing in the window.
pub fn session(path: &Path, window: Window, kept: Option<&Path>) -> Option<Session> {
    let path = transcript::allowed(path).ok()?;
    let mut counts = Counts::default();
    let mut date = String::new();
    let main = count(&path, false, window, &mut counts, &mut date);
    let mut subagents = 0;
    let mut arms = Arms::default();
    for subagent in subagent_transcripts(&path, window) {
        let mut own = Counts::default();
        if count(&subagent, true, window, &mut own, &mut date).counts_transcript() {
            subagents += 1;
            if let Some(arm) = kept.and_then(|kept| Arms::arm_of(kept, &path, &subagent)) {
                arms.add(arm, &own);
            }
        }
        counts.merge(&own);
    }
    if !main.counts_transcript() && subagents == 0 {
        return None;
    }
    let name = crate::sessions::session_name(&path);
    counts.hinted_outside =
        kept.map_or(0, |kept| crate::sessions::outside_hints::count(kept, &name));
    Some(Session {
        name,
        agent: Agent::Claude,
        date,
        counted_from: main.counted_from(),
        subagents: Some(subagents),
        counts,
        arms,
    })
}

/// Adds the calls of one transcript in `window` and the size of their
/// answers; `date` ends as the latest call counted. Every entry is read,
/// so a call before the window still names the answer after it and the
/// cache's clock runs on, but one outside it adds only to a count that is
/// dropped.
fn count(
    path: &Path,
    is_subagent: bool,
    window: Window,
    counts: &mut Counts,
    date: &mut String,
) -> window::Cut {
    let mut cut = window::Cut::new(window);
    let Ok(file) = std::fs::File::open(path) else {
        return cut;
    };
    let mut dropped = Counts::default();
    let mut ledger = Ledger::default();
    let mut tracker = episodes::Tracker::new(is_subagent);
    let mut turns: usize = 0;
    let mut development = development::Development::default();
    let mut cost = cost::Tracker::new(is_subagent);
    // Read as bytes: a line that is not UTF-8 is skipped alone, where
    // `lines()` would end the read of the whole rest of the transcript.
    for bytes in BufReader::new(file).split(b'\n').map_while(Result::ok) {
        let Ok(line) = std::str::from_utf8(&bytes) else {
            continue;
        };
        if !line.contains(TOOL_USE_MARK)
            && !line.contains(RESULT_MARK)
            && !line.contains(ASSISTANT_MARK)
            && !line.contains(USER_MARK)
            && !is_cause_attachment(line)
        {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if event["type"] == ATTACHMENT {
            cost.on_attachment(&event);
            continue;
        }
        let counted = cut.admits(&event);
        let prompt =
            event["type"] == USER && super::reads::has_user_text(&event["message"]["content"]);
        ledger.event(&event, counted && !prompt);
        let counts: &mut Counts = match counted {
            true => &mut *counts,
            false => &mut dropped,
        };
        if event["type"] == USER {
            if let Some(blocks) = event["message"]["content"].as_array() {
                answered(blocks, &mut ledger, counts, &mut tracker);
            }
            cost.on_user(&event);
            tracker.on_user(&event);
            continue;
        }
        if event["type"] != ASSISTANT {
            continue;
        }
        turns += usize::from(counted);
        cost.on_assistant(&event, &mut counts.cost);
        let Some(blocks) = event["message"]["content"].as_array() else {
            tracker.on_assistant(&event, &[], &mut counts.episodes);
            continue;
        };
        let calls: Vec<&Value> = blocks
            .iter()
            .filter(|block| block["type"] == "tool_use")
            .collect();
        let mut classified: Vec<(&Value, Call)> = Vec::with_capacity(calls.len());
        let cwd = event["cwd"].as_str().unwrap_or_default();
        for block in &calls {
            let name = block["name"].as_str().unwrap_or_default();
            let call = classify(name, &block["input"]);
            if development.is_development(&call, &block["input"], cwd) {
                continue;
            }
            ledger.ask(block["id"].as_str(), name, &block["input"], &call, counts);
            classified.push((*block, call));
        }
        tracker.on_assistant(&event, &classified, &mut counts.episodes);
        for (block, call) in classified {
            counts.add_input(call, &block["input"]);
        }
        let at: String = event["timestamp"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(DATE_CHARS)
            .collect();
        if counted && !calls.is_empty() && at > *date {
            *date = at;
        }
    }
    if cut.counts_transcript() {
        counts.breakdown.record_transcript(is_subagent, turns);
    }
    cut
}

/// Whether `line` may be an attachment that names why the prompt changed.
fn is_cause_attachment(line: &str) -> bool {
    line.contains(ATTACHMENT_MARK) && changed_cause::MARKS.iter().any(|mark| line.contains(mark))
}

/// Each answer counts once, under the kind of the call it answers; one to
/// a call this transcript never made counts nowhere.
fn answered(
    blocks: &[Value],
    ledger: &mut Ledger,
    counts: &mut Counts,
    tracker: &mut episodes::Tracker,
) {
    for block in blocks.iter().filter(|block| block["type"] == "tool_result") {
        let id = block["tool_use_id"].as_str().unwrap_or_default();
        let bytes = text_bytes(&block["content"]);
        if ledger.answer(id, bytes, counts) {
            tracker.record_answer(id, bytes);
        }
    }
}

/// The transcripts of a session's subagents, `<session>/subagents/*.jsonl`:
/// regular files only (no link), each a transcript by `transcript::allowed`,
/// and none last written before `window`, which holds nothing in it.
fn subagent_transcripts(session: &Path, window: Window) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(session.with_extension("").join(SUBAGENTS_DIR)) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| window.may_hold(entry))
        .map(|entry| entry.path())
        .filter(|path| transcript::allowed(path).is_ok())
        .collect();
    found.sort();
    found
}
