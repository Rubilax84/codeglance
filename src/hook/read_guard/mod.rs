//! `PreToolUse`: a long source file read whole is refused, and the refusal
//! names the outline as the way in. A range that takes most of the file is
//! a whole read too: it costs as much, and it is how an agent refused once
//! reads the file anyway. Hooks run in subagents too, where a line in the
//! prompt asking for the outline first does not reach and a deferred tool
//! goes unseen.
//!
//! It only ever refuses or stays silent: whatever it cannot judge (another
//! tool, a range over a part of the file, a language without an outliner,
//! a file outside git or ignored by it, input it cannot parse) runs as
//! asked.

mod reads;

use super::BASH_TOOL;
use crate::outline::Outliners;
use crate::outlines::{MAX_PARSE_BYTES, count_lines};
use crate::repo::Root;
use reads::{FileRead, file_reads};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// A file up to this many lines is cheaper to read than to outline first.
pub const LONG_FILE_LINES: usize = 150;
/// A range that takes at least this share of a long file, in percent,
/// reads it whole: what it leaves unread is too little for the outline to
/// pay for itself.
pub const MOST_OF_A_FILE_PERCENT: usize = 80;

/// A file that is too long to read whole, as the agent should name it,
/// with the lines of the range that took most of it.
struct LongFile {
    /// From its repository's top level, or from the folder of repositories
    /// the session works in, where the tools started there name it so.
    relative: String,
    file: PathBuf,
    lines: usize,
    range: Option<(usize, usize)>,
}

impl LongFile {
    fn describe(&self) -> String {
        match self.range {
            Some((first, last)) => format!(
                "lines {first}-{last} of {} are most of its {} lines",
                self.relative, self.lines
            ),
            None => format!("{} is {} lines", self.relative, self.lines),
        }
    }
}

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
        let mut long: Vec<LongFile> = file_reads(event)
            .iter()
            .filter_map(|read| self.long_file(read))
            .collect();
        if let Some(folder) = long.first().and_then(|_| folder_of(event)) {
            for file in &mut long {
                if let Some(relative) = file.file.strip_prefix(&folder).ok().and_then(Path::to_str)
                {
                    file.relative = relative.to_owned();
                }
            }
        }
        let first = &long.first()?.relative;
        let files: Vec<String> = long.iter().map(LongFile::describe).collect();
        Some(format!(
            "{}. Outline it first: map_file from the codeglance MCP server, or \
             `codeglance file {first}` in Bash. Then read only the line range you need \
             (Read with offset and limit, or sed -n), or one definition by its name with \
             read_symbol (`codeglance read <name>`){}.",
            files.join(", "),
            match event["tool_name"].as_str() == Some(BASH_TOOL) {
                true => ", and run the rest of the command without reading the whole file",
                false => "",
            }
        ))
    }

    /// `read` when it would take most of a file map_file outlines that is
    /// longer than `LONG_FILE_LINES`.
    fn long_file(&self, read: &FileRead) -> Option<LongFile> {
        self.outliners.for_path(read.path.to_str()?)?;
        let file = std::fs::canonicalize(&read.path).ok()?;
        let size = std::fs::metadata(&file).ok()?;
        if size.len() > MAX_PARSE_BYTES as u64 {
            return None;
        }
        let root = file.ancestors().find(|dir| dir.join(".git").exists())?;
        let lines = count_lines(&std::fs::read(&file).ok()?);
        if lines <= LONG_FILE_LINES || read.taken(lines) * 100 < lines * MOST_OF_A_FILE_PERCENT {
            return None;
        }
        let relative = file.strip_prefix(root).ok()?.to_str()?;
        if git_ignores(root, relative) {
            return None;
        }
        Some(LongFile {
            relative: relative.to_owned(),
            file: file.clone(),
            lines,
            range: read.is_ranged().then(|| (read.first, read.last(lines))),
        })
    }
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

/// An ignored file is one map_file refuses, so it is no way in.
fn git_ignores(root: &Path, relative: &str) -> bool {
    crate::repo::git::command(root)
        .args(["check-ignore", "-q", "--", relative])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
