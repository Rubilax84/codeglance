//! `PreToolUse`: a long source file read whole is refused, and the refusal
//! names the outline as the way in. A range that takes most of the file is
//! a whole read too: it costs as much, and it is how an agent refused once
//! reads the file anyway. Hooks run in subagents too, where a line in the
//! prompt asking for the outline first does not reach and a deferred tool
//! goes unseen.
//!
//! Several files read whole in one call are judged together too: past
//! `TOGETHER_LINES` between them they cost what a long file does.
//!
//! It only ever refuses or stays silent: whatever it cannot judge (another
//! tool, a range over a part of the file, a language without an outliner,
//! a file outside git or ignored by it, input it cannot parse) runs as
//! asked.

mod reads;
mod source;
mod together;

pub use together::TOGETHER_LINES;

use super::BASH_TOOL;
use crate::outline::Outliners;
use crate::repo::Root;
use reads::file_reads;
use serde_json::{Value, json};
use source::SourceRead;
use std::path::{Path, PathBuf};

/// A file up to this many lines is cheaper to read than to outline first.
pub const LONG_FILE_LINES: usize = 150;
/// A range that takes at least this share of a long file, in percent,
/// reads it whole: what it leaves unread is too little for the outline to
/// pay for itself.
pub const MOST_OF_A_FILE_PERCENT: usize = 80;

pub struct ReadGuard {
    outliners: Outliners,
}

impl ReadGuard {
    pub fn new(outliners: Outliners) -> Self {
        ReadGuard { outliners }
    }

    pub fn standard() -> Self {
        ReadGuard::new(Outliners::code())
    }

    /// Why the tool call of this `PreToolUse` event should not run, or
    /// `None` to let it run.
    pub fn refusal(&self, event: &Value) -> Option<String> {
        let reads: Vec<SourceRead> = file_reads(event)
            .iter()
            .filter_map(|read| SourceRead::of(&self.outliners, read))
            .collect();
        let long: Vec<&SourceRead> = reads.iter().filter(|read| is_long(read)).collect();
        let (refused, together) = match long.is_empty() {
            false => (long, false),
            true => (together::read_whole_together(&reads)?, true),
        };
        let folder = folder_of(event);
        let names: Vec<String> = refused
            .iter()
            .map(|read| name_of(read, folder.as_deref()))
            .collect();
        let what = match together {
            false => refused
                .iter()
                .zip(&names)
                .map(|(read, name)| describe_long(read, name))
                .collect::<Vec<_>>()
                .join(", "),
            true => format!(
                "{} are {} lines together, read whole",
                refused
                    .iter()
                    .zip(&names)
                    .map(|(read, name)| format!("{name} ({} lines)", read.taken))
                    .collect::<Vec<_>>()
                    .join(", "),
                refused.iter().map(|read| read.taken).sum::<usize>()
            ),
        };
        Some(format!(
            "{what}. Outline {} first: map_file from the codeglance MCP server, or \
             `codeglance file {}` in Bash. Then read only the line range you need \
             (Read with offset and limit, or sed -n), or one definition by its name with \
             read_symbol (`codeglance read <name>`){}.",
            match together {
                false => "it",
                true => "them",
            },
            names[0],
            match event["tool_name"].as_str() == Some(BASH_TOOL) {
                true => ", and run the rest of the command without reading the whole file",
                false => "",
            }
        ))
    }
}

/// Whether `read` takes most of a file longer than `LONG_FILE_LINES` that
/// git does not ignore.
fn is_long(read: &SourceRead) -> bool {
    read.lines > LONG_FILE_LINES && read.takes_most() && !read.ignored()
}

fn describe_long(read: &SourceRead, name: &str) -> String {
    match read.range {
        Some((first, last)) => format!(
            "lines {first}-{last} of {name} are most of its {} lines",
            read.lines
        ),
        None => format!("{name} is {} lines", read.lines),
    }
}

/// The file as the agent should name it: from its repository's top level,
/// or from the folder of repositories the session works in, where the
/// tools started there name it so.
fn name_of(read: &SourceRead, folder: Option<&Path>) -> String {
    folder
        .and_then(|folder| read.file.strip_prefix(folder).ok())
        .and_then(Path::to_str)
        .map_or_else(|| read.relative.clone(), str::to_owned)
}

/// The hook's answer on stdout that refuses the tool call with `reason`.
pub fn refusal_output(reason: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    })
}

/// The folder of repositories the session works in, whose tools name a
/// file from there and not from its own repository's top level.
fn folder_of(event: &Value) -> Option<PathBuf> {
    let root = Root::find(Path::new(event["cwd"].as_str()?)).ok()?;
    root.repository()
        .is_none()
        .then(|| std::fs::canonicalize(root.dir()).ok())?
}
