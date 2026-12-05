//! How the agents of a project looked things up: over its latest sessions
//! and their subagents, how many lookups went to codeglance, to grep and
//! to a language server, and how files were read, whole or by range.
//! Measured on the work that was done, not on a test run, so a rule added
//! to CLAUDE.md can be judged by the sessions after it. Only the counts
//! are printed, never what a session said.

mod call;
mod json;
mod render;

pub use call::{Call, classify};

use crate::transcript;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

const SUBAGENTS_DIR: &str = "subagents";
/// A line holds a call only if it holds this; the rest are not parsed.
const TOOL_USE_MARK: &str = "\"tool_use\"";
const DATE_CHARS: usize = 10;
/// The calls an agent made; a request log (`api-request-blob`) repeats them.
const ASSISTANT: &str = "assistant";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    /// By tool or command.
    pub codeglance: BTreeMap<String, usize>,
    pub grep: usize,
    pub grep_in_bash: usize,
    pub lsp: usize,
    pub read_whole: usize,
    pub read_range: usize,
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
            Call::Other => {}
        }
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
    /// `YYYY-MM-DD` of its last call, empty when it made none.
    pub date: String,
    pub subagents: usize,
    pub counts: Counts,
}

/// The counts of `paths`, newest first as given, and all of them.
pub fn report(paths: &[PathBuf]) -> String {
    render::report(&sessions(paths))
}

/// The counts of `paths` all together, as one JSON object.
pub fn report_json(paths: &[PathBuf]) -> String {
    json::report(&sessions(paths))
}

fn sessions(paths: &[PathBuf]) -> Vec<Session> {
    paths.iter().filter_map(|path| session(path)).collect()
}

/// A file that is no transcript is no session.
pub fn session(path: &Path) -> Option<Session> {
    let path = transcript::allowed(path).ok()?;
    let mut counts = Counts::default();
    let mut date = String::new();
    count(&path, &mut counts, &mut date);
    let subagents = subagent_transcripts(&path);
    for subagent in &subagents {
        count(subagent, &mut counts, &mut date);
    }
    Some(Session {
        name: crate::recall::session_name(&path),
        date,
        subagents: subagents.len(),
        counts,
    })
}

/// Adds the calls of one transcript; `date` ends as the latest one seen.
fn count(path: &Path, counts: &mut Counts, date: &mut String) {
    let Ok(file) = std::fs::File::open(path) else {
        return;
    };
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if !line.contains(TOOL_USE_MARK) {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if event["type"] != ASSISTANT {
            continue;
        }
        let Some(blocks) = event["message"]["content"].as_array() else {
            continue;
        };
        let calls: Vec<&Value> = blocks
            .iter()
            .filter(|block| block["type"] == "tool_use")
            .collect();
        for block in &calls {
            counts.add(classify(
                block["name"].as_str().unwrap_or_default(),
                &block["input"],
            ));
        }
        let at: String = event["timestamp"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(DATE_CHARS)
            .collect();
        if !calls.is_empty() && at > *date {
            *date = at;
        }
    }
}

/// The transcripts of a session's subagents, `<session>/subagents/*.jsonl`:
/// regular files only (no link), each a transcript by `transcript::allowed`.
fn subagent_transcripts(session: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(session.with_extension("").join(SUBAGENTS_DIR)) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| transcript::allowed(path).is_ok())
        .collect();
    found.sort();
    found
}
