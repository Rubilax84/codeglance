//! Fine-grained breakdown of tool calls and answers: Bash programs, Read
//! extension groups, other tool names, and main vs subagent assistant turns.

use crate::outline::{extension, is_code_path};
use crate::shell::{self, Segment};
use serde::Serialize;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::BTreeMap;

pub const GIT_DIFF: &str = "git diff";
pub const GIT_SHOW: &str = "git show";
pub const GIT_LOG: &str = "git log";
pub const GIT: &str = "git";
pub const CARGO: &str = "cargo";
pub const NODE_TOOLS: &str = "node-tools";
pub const CAT: &str = "cat";
pub const SED: &str = "sed";
pub const HEAD_TAIL: &str = "head/tail";
pub const LS_FIND: &str = "ls/find";
pub const PYTHON: &str = "python";
pub const CURL: &str = "curl";
pub const GH_GLAB: &str = "gh/glab";
pub const OTHER: &str = "other";

pub(crate) const PICTURE_KEY: &str = "picture";
const MCP_PREFIX: &str = "mcp__";
const MCP_SEP: &str = "__";
const CD: &str = "cd";

pub const EXT_CODE: &str = "code";
pub const EXT_MD: &str = "md";
pub const EXT_JSON: &str = "json";
pub const EXT_JSONL: &str = "jsonl";
pub const EXT_LOG: &str = "log";
pub const EXT_OTHER: &str = "other";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Bucket {
    pub calls: usize,
    pub bytes: u64,
}

impl Bucket {
    pub fn merge(&mut self, other: Bucket) {
        self.calls += other.calls;
        self.bytes += other.bytes;
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Turns {
    pub transcripts: usize,
    pub turns: usize,
}

impl Turns {
    pub fn merge(&mut self, other: Turns) {
        self.transcripts += other.transcripts;
        self.turns += other.turns;
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Breakdown {
    /// Non-lookup tools (Bash by program group, other tools by name, picture reads).
    pub other: BTreeMap<String, Bucket>,
    /// Whole and range reads grouped by file extension.
    pub read_by_ext: BTreeMap<&'static str, Bucket>,
    pub main: Turns,
    pub subagent: Turns,
}

impl Breakdown {
    pub fn add_other_call(&mut self, key: String) {
        self.other.entry(key).or_default().calls += 1;
    }

    pub fn add_other_bytes(&mut self, key: &str, bytes: u64) {
        if let Some(bucket) = self.other.get_mut(key) {
            bucket.bytes += bytes;
        } else {
            self.other
                .insert(key.to_owned(), Bucket { calls: 0, bytes });
        }
    }

    pub fn add_read_call(&mut self, ext: &'static str) {
        self.read_by_ext.entry(ext).or_default().calls += 1;
    }

    pub fn add_read_bytes(&mut self, ext: &'static str, bytes: u64) {
        self.read_by_ext.entry(ext).or_default().bytes += bytes;
    }

    pub fn record_transcript(&mut self, is_subagent: bool, turns: usize) {
        let side = if is_subagent {
            &mut self.subagent
        } else {
            &mut self.main
        };
        side.transcripts += 1;
        side.turns += turns;
    }

    pub fn merge(&mut self, other: &Breakdown) {
        for (key, bucket) in &other.other {
            self.other.entry(key.clone()).or_default().merge(*bucket);
        }
        for (&ext, bucket) in &other.read_by_ext {
            self.read_by_ext.entry(ext).or_default().merge(*bucket);
        }
        self.main.merge(other.main);
        self.subagent.merge(other.subagent);
    }

    /// Top `limit` entries of `other` by answer bytes, then calls, then name.
    pub fn top_other(&self, limit: usize) -> Vec<(&str, Bucket)> {
        let mut ranked = by_bytes(self.other.iter());
        ranked.truncate(limit);
        ranked
    }

    /// Read extension groups ordered by answer bytes, then calls, then group name.
    pub fn reads_by_bytes(&self) -> Vec<(&str, Bucket)> {
        by_bytes(self.read_by_ext.iter())
    }
}

fn by_bytes<'a, K: AsRef<str> + 'a>(
    entries: impl Iterator<Item = (&'a K, &'a Bucket)>,
) -> Vec<(&'a str, Bucket)> {
    let mut ranked: Vec<(&'a str, Bucket)> = entries
        .map(|(key, &bucket)| (key.as_ref(), bucket))
        .collect();
    ranked.sort_by_key(|&(key, bucket)| (Reverse(bucket.bytes), Reverse(bucket.calls), key));
    ranked
}

/// The program group of the first unpiped non-`cd` segment of a Bash command.
pub(crate) fn bash_group(segments: &[Segment]) -> &'static str {
    let Some(words) = segments.iter().find_map(|segment| {
        if segment.piped {
            return None;
        }
        let all = shell::words(&segment.text);
        let words = shell::command(&all);
        let first = words.first()?;
        if shell::program(first) == CD {
            return None;
        }
        Some(words.to_vec())
    }) else {
        return OTHER;
    };
    match shell::program(&words[0]) {
        "git" => match git_subcommand(&words[1..]) {
            Some("diff") => GIT_DIFF,
            Some("show") => GIT_SHOW,
            Some("log") => GIT_LOG,
            _ => GIT,
        },
        "cargo" => CARGO,
        "npm" | "npx" | "pnpm" | "yarn" | "nx" => NODE_TOOLS,
        "cat" => CAT,
        "sed" => SED,
        "head" | "tail" => HEAD_TAIL,
        "ls" | "find" => LS_FIND,
        "python" | "python3" => PYTHON,
        "curl" => CURL,
        "gh" | "glab" => GH_GLAB,
        _ => OTHER,
    }
}

/// First git subcommand after any leading flags (`-C <dir>`, `--no-pager`).
fn git_subcommand(args: &[String]) -> Option<&str> {
    let mut iter = args.iter();
    while let Some(word) = iter.next() {
        if matches!(word.as_str(), "-C" | "-c" | "--git-dir" | "--work-tree") {
            let _ = iter.next();
        } else if !word.starts_with('-') {
            return Some(word.as_str());
        }
    }
    None
}

/// Extension group for a Read tool input.
pub fn read_group(input: &Value) -> &'static str {
    let path = input["file_path"].as_str().unwrap_or_default();
    if is_code_path(path) {
        return EXT_CODE;
    }
    match extension(path).as_str() {
        "md" | "markdown" => EXT_MD,
        "json" => EXT_JSON,
        "jsonl" => EXT_JSONL,
        "log" => EXT_LOG,
        _ => EXT_OTHER,
    }
}

/// Tool key for a non-Bash, non-Read tool: MCP tools reduce `mcp__server__tool`
/// to `mcp__server`; other tools keep their name.
pub(crate) fn tool_key(name: &str) -> String {
    if name.is_empty() {
        return OTHER.to_owned();
    }
    if let Some(rest) = name.strip_prefix(MCP_PREFIX)
        && let Some((server, _)) = rest.split_once(MCP_SEP)
        && !server.is_empty()
    {
        return format!("{MCP_PREFIX}{server}");
    }
    name.to_owned()
}
