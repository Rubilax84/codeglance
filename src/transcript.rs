//! A Claude Code session transcript (one JSON object per line) as the
//! entries a search can find: what the user said, what the assistant said,
//! and each tool call together with its result. Compaction drops the
//! details of a long session from the context; the transcript keeps them.

use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

const TRANSCRIPT_EXTENSION: &str = "jsonl";
/// Every Claude Code configuration keeps its transcripts under
/// `<config>/projects/`; a config directory's name starts with this.
const CONFIG_DIR_PREFIX: &str = ".claude";
const PROJECTS_DIR: &str = "projects";
/// What every tool call that runs a recall contains: its own entries would
/// only find themselves.
const RECALL_MARKS: [&str; 2] = ["recall", "--transcript"];
/// The flag Claude Code sets on the message that holds a compaction's summary.
const COMPACT_SUMMARY_KEY: &str = "isCompactSummary";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    User,
    Assistant,
    /// A tool call, named by its tool.
    Tool(String),
}

impl EntryKind {
    pub fn label(&self) -> &str {
        match self {
            EntryKind::User => "user",
            EntryKind::Assistant => "assistant",
            EntryKind::Tool(name) => name,
        }
    }
}

/// One thing that happened in the session, in order; `number` counts from 1
/// and is how an entry is asked for again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub number: usize,
    /// `YYYY-MM-DD HH:MM`, as the transcript records it (UTC).
    pub time: String,
    pub kind: EntryKind,
    /// Verbatim: a tool call is its input (`field: value` lines), then `=> `
    /// and its result.
    pub text: String,
}

/// The entries of `jsonl`, in order. Lines that are not JSON, subagent
/// lines, compaction summaries and recalls themselves are left out.
pub fn entries(jsonl: &str) -> Vec<Entry> {
    let mut reader = Reader::default();
    for line in jsonl.lines() {
        if let Ok(event) = serde_json::from_str::<Value>(line) {
            reader.event(&event);
        }
    }
    reader.entries
}

/// The entries so far, and where each tool call waits for its result.
#[derive(Default)]
struct Reader {
    entries: Vec<Entry>,
    calls: HashMap<String, usize>,
}

impl Reader {
    fn event(&mut self, event: &Value) {
        if event["isSidechain"] == true || event[COMPACT_SUMMARY_KEY] == true {
            return;
        }
        let role = match event["type"].as_str() {
            Some("user") => EntryKind::User,
            Some("assistant") => EntryKind::Assistant,
            _ => return,
        };
        let time = minute(event["timestamp"].as_str().unwrap_or_default());
        match &event["message"]["content"] {
            Value::String(text) if !text.trim().is_empty() => {
                self.push(&time, role, text.clone());
            }
            Value::Array(blocks) => blocks
                .iter()
                .for_each(|block| self.block(&time, &role, block)),
            _ => {}
        }
    }

    fn block(&mut self, time: &str, role: &EntryKind, block: &Value) {
        match block["type"].as_str() {
            Some("text") => {
                let text = block["text"].as_str().unwrap_or_default();
                if !text.trim().is_empty() {
                    self.push(time, role.clone(), text.to_owned());
                }
            }
            Some("tool_use") => {
                let input = input_text(&block["input"]);
                if RECALL_MARKS.iter().all(|mark| input.contains(mark)) {
                    return;
                }
                let name = block["name"].as_str().unwrap_or("tool").to_owned();
                let index = self.push(time, EntryKind::Tool(name), input);
                if let Some(id) = block["id"].as_str() {
                    self.calls.insert(id.to_owned(), index);
                }
            }
            Some("tool_result") => {
                let call = block["tool_use_id"]
                    .as_str()
                    .and_then(|id| self.calls.get(id));
                if let Some(&index) = call {
                    let entry = &mut self.entries[index];
                    entry.text.push_str("\n=> ");
                    entry.text.push_str(&result_text(&block["content"]));
                }
            }
            _ => {}
        }
    }

    /// Adds an entry; returns its index.
    fn push(&mut self, time: &str, kind: EntryKind, text: String) -> usize {
        self.entries.push(Entry {
            number: self.entries.len() + 1,
            time: time.to_owned(),
            kind,
            text,
        });
        self.entries.len() - 1
    }
}

/// The summary written by the latest compaction, if the session has had one.
pub fn latest_summary(jsonl: &str) -> Option<String> {
    jsonl
        .lines()
        .rev()
        .filter(|line| line.contains(COMPACT_SUMMARY_KEY))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event[COMPACT_SUMMARY_KEY] == true)
        .find_map(|event| content_text(&event["message"]["content"]))
}

/// `path` canonical, when it is a transcript: a `.jsonl` file under a
/// Claude Code configuration's `projects/` directory. A recall reads only
/// that, whatever path a model or a hook hands it.
pub fn allowed(path: &Path) -> Result<PathBuf> {
    let file = std::fs::canonicalize(path)
        .with_context(|| format!("no transcript at {}", path.display()))?;
    let is_transcript = file.is_file()
        && file
            .extension()
            .is_some_and(|ext| ext == TRANSCRIPT_EXTENSION)
        && file
            .ancestors()
            .any(|dir| dir.ends_with(PROJECTS_DIR) && in_config_dir(dir));
    if !is_transcript {
        bail!(
            "{} is not a Claude Code transcript (a .jsonl under <config>/projects/)",
            file.display()
        );
    }
    Ok(file)
}

fn in_config_dir(projects: &Path) -> bool {
    match projects
        .parent()
        .and_then(|dir| dir.components().next_back())
    {
        Some(Component::Normal(name)) => name.to_string_lossy().starts_with(CONFIG_DIR_PREFIX),
        _ => false,
    }
}

/// A tool call's input as `field: value` lines, a string as it is (a
/// command reads as a command, not as escaped JSON) and anything else as
/// JSON.
fn input_text(input: &Value) -> String {
    match input {
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| match value {
                Value::String(text) => format!("{name}: {text}"),
                other => format!("{name}: {other}"),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

/// `2026-12-03T09:17:44.120Z` as `2026-12-03 09:17`.
fn minute(timestamp: &str) -> String {
    timestamp
        .get(..16)
        .unwrap_or(timestamp)
        .replacen('T', " ", 1)
}

/// A tool result's text: a string, or its text blocks joined; an image is
/// only named.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .map(|block| match block["type"].as_str() {
                Some("text") => block["text"].as_str().unwrap_or_default().to_owned(),
                Some(other) => format!("[{other}]"),
                None => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn content_text(content: &Value) -> Option<String> {
    let text = result_text(content);
    (!text.trim().is_empty()).then_some(text)
}
