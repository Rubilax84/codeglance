//! How the agents of a project looked things up: over its latest sessions
//! and their subagents, how many lookups went to codeglance, to grep and
//! to a language server, and how files were read, whole or by range; and
//! how much text each kind of call answered with, the part of the context
//! it took.
//! A shell command that only prints files is a read like the Read tool's.
//! Calls of `codeglance recall` made while developing it are left out.
//! Measured on the work that was done, not on a test run, so a rule added
//! to CLAUDE.md can be judged by the sessions after it. Only the counts
//! are printed, never what a session said.

mod arms;
mod call;
mod cost;
mod development;
mod episodes;
mod grep_target;
mod json;
mod other;
mod reads;
mod render;
mod timestamp;
mod window;

pub use arms::{ArmTotals, Arms};
pub use call::{Call, classify, read_file};
pub use cost::Cost;
pub use episodes::{Episode, EpisodeSummary, Episodes};
pub use other::{Breakdown, Bucket, Turns, read_group};
pub use window::Window;

use crate::transcript;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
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
const DATE_CHARS: usize = 10;
/// The calls an agent made; a request log (`api-request-blob`) repeats them.
const ASSISTANT: &str = "assistant";
/// The answers come back in the next user turn.
const USER: &str = "user";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    /// By tool or command.
    pub codeglance: BTreeMap<String, usize>,
    pub grep: usize,
    pub grep_in_bash: usize,
    pub lsp: usize,
    pub read_whole: usize,
    pub read_range: usize,
    /// Bytes of text the calls of each [`Call::kind`] answered with.
    pub output: BTreeMap<&'static str, u64>,
    pub breakdown: Breakdown,
    pub episodes: Episodes,
    pub cost: Cost,
}

impl Counts {
    pub fn add(&mut self, call: Call) {
        match call {
            Call::Codeglance(tool) => *self.codeglance.entry(tool).or_default() += 1,
            Call::Grep => self.grep += 1,
            Call::GrepInBash => self.grep_in_bash += 1,
            Call::Lsp => self.lsp += 1,
            Call::ReadWhole => self.read_whole += 1,
            Call::ReadRange => self.read_range += 1,
            Call::Other(key) => self.breakdown.add_other_call(key),
        }
    }

    pub fn add_output(&mut self, kind: &'static str, bytes: u64) {
        *self.output.entry(kind).or_default() += bytes;
    }

    pub fn merge(&mut self, other: &Counts) {
        for (tool, count) in &other.codeglance {
            *self.codeglance.entry(tool.clone()).or_default() += count;
        }
        self.grep += other.grep;
        self.grep_in_bash += other.grep_in_bash;
        self.lsp += other.lsp;
        self.read_whole += other.read_whole;
        self.read_range += other.read_range;
        for (kind, bytes) in &other.output {
            self.add_output(kind, *bytes);
        }
        self.breakdown.merge(&other.breakdown);
        self.episodes.merge(&other.episodes);
        self.cost.merge(&other.cost);
    }

    pub fn codeglance_total(&self) -> usize {
        self.codeglance.values().sum()
    }

    pub fn greps(&self) -> usize {
        self.grep + self.grep_in_bash
    }

    /// Every lookup: codeglance, grep and the language server.
    pub fn lookups(&self) -> usize {
        self.codeglance_total() + self.greps() + self.lsp
    }
}

/// One session with its subagents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub name: String,
    /// `YYYY-MM-DD` of its last call counted, empty when it made none.
    pub date: String,
    /// `MM-DD` of its first entry counted, when the window left earlier
    /// ones out.
    pub counted_from: Option<String>,
    pub subagents: usize,
    pub counts: Counts,
    /// Its subagents' counts by the orientation arm each was drawn into.
    pub arms: Arms,
}

/// The counts of `paths` in `window`, newest first as given, and all of
/// them; with `kept`, the sessions' folders, their subagents by arm too.
pub fn report(paths: &[PathBuf], window: Window, kept: Option<&Path>) -> String {
    render::report(&sessions(paths, window, kept))
}

/// The counts of `paths` in `window` all together, as one JSON object.
pub fn report_json(paths: &[PathBuf], window: Window, kept: Option<&Path>) -> String {
    json::report(&sessions(paths, window, kept))
}

fn sessions(paths: &[PathBuf], window: Window, kept: Option<&Path>) -> Vec<Session> {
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
    Some(Session {
        name: crate::sessions::session_name(&path),
        date,
        counted_from: main.counted_from(),
        subagents,
        counts,
        arms,
    })
}

enum Detail {
    None,
    Other(String),
    ReadExt(&'static str),
}

struct Asked {
    kind: &'static str,
    detail: Detail,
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
    let mut asked: HashMap<String, Asked> = HashMap::new();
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
        {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let counted = cut.admits(&event);
        let counts: &mut Counts = match counted {
            true => &mut *counts,
            false => &mut dropped,
        };
        if event["type"] == USER {
            if let Some(blocks) = event["message"]["content"].as_array() {
                answered(blocks, &mut asked, counts, &mut tracker);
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
            let call = classify(block["name"].as_str().unwrap_or_default(), &block["input"]);
            if development.is_development(&call, &block["input"], cwd) {
                continue;
            }
            let detail = match &call {
                Call::Other(key) => Detail::Other(key.clone()),
                Call::ReadWhole | Call::ReadRange => {
                    let ext = read_group(&read_file(
                        block["name"].as_str().unwrap_or_default(),
                        &block["input"],
                    ));
                    counts.breakdown.add_read_call(ext);
                    Detail::ReadExt(ext)
                }
                _ => Detail::None,
            };
            if let Some(id) = block["id"].as_str() {
                asked.insert(
                    id.to_owned(),
                    Asked {
                        kind: call.kind(),
                        detail,
                    },
                );
            }
            classified.push((*block, call));
        }
        tracker.on_assistant(&event, &classified, &mut counts.episodes);
        for (_, call) in classified {
            counts.add(call);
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

/// Each answer counts once, under the kind of the call it answers; one to
/// a call this transcript never made counts nowhere.
fn answered(
    blocks: &[Value],
    asked: &mut HashMap<String, Asked>,
    counts: &mut Counts,
    tracker: &mut episodes::Tracker,
) {
    for block in blocks.iter().filter(|block| block["type"] == "tool_result") {
        let id = block["tool_use_id"].as_str().unwrap_or_default();
        if let Some(call) = asked.remove(id) {
            let bytes = text_bytes(&block["content"]);
            tracker.record_answer(id, bytes);
            counts.add_output(call.kind, bytes);
            match call.detail {
                Detail::Other(key) => counts.breakdown.add_other_bytes(&key, bytes),
                Detail::ReadExt(ext) => counts.breakdown.add_read_bytes(ext, bytes),
                Detail::None => {}
            }
        }
    }
}

/// The text of an answer: a string, or the text of its parts (a picture
/// has none).
fn text_bytes(content: &Value) -> u64 {
    let bytes = match content {
        Value::String(text) => text.len(),
        Value::Array(parts) => parts
            .iter()
            .map(|part| part["text"].as_str().map_or(0, str::len))
            .sum(),
        _ => 0,
    };
    bytes as u64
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
