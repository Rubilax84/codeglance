//! A Claude Code `PreToolUse` hook: a long source file read whole is
//! refused, and the refusal names the outline as the way in. Hooks run in
//! subagents too, where a line in the prompt asking for the outline first
//! does not reach and a deferred tool goes unseen.
//!
//! It only ever refuses or stays silent: whatever it cannot judge (another
//! tool, a ranged read, a language without an outliner, a file outside git
//! or ignored by it, input it cannot parse) runs as asked.

use crate::outline::Outliners;
use crate::outlines::{MAX_PARSE_BYTES, count_lines};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A file up to this many lines is cheaper to read than to outline first.
pub const LONG_FILE_LINES: usize = 150;
const READ_TOOL: &str = "Read";
const BASH_TOOL: &str = "Bash";
/// Characters that make a command more than one plain `cat` of one file.
const SHELL_SPECIAL: &[char] = &[
    '|', '&', ';', '<', '>', '$', '`', '*', '?', '(', ')', '"', '\'', '\\',
];

/// What a tool call is about to read from its start: the file, and the
/// number of lines it stops at, if it gave one.
#[derive(Debug, PartialEq, Eq)]
struct WholeRead {
    path: PathBuf,
    limit: Option<usize>,
}

pub struct ReadGuard {
    outliners: Outliners,
}

impl ReadGuard {
    pub fn new(outliners: Outliners) -> Self {
        ReadGuard { outliners }
    }

    pub fn standard() -> Self {
        ReadGuard::new(Outliners::standard())
    }

    /// Why the tool call of this `PreToolUse` event should not run, or
    /// `None` to let it run.
    pub fn refusal(&self, event: &Value) -> Option<String> {
        let read = whole_read(event)?;
        let path = read.path.to_str()?;
        self.outliners.for_path(path)?;
        let file = std::fs::canonicalize(&read.path).ok()?;
        let size = std::fs::metadata(&file).ok()?;
        if size.len() > MAX_PARSE_BYTES as u64 {
            return None;
        }
        let root = file.ancestors().find(|dir| dir.join(".git").exists())?;
        let lines = count_lines(&std::fs::read(&file).ok()?);
        if lines <= LONG_FILE_LINES || read.limit.is_some_and(|limit| limit < lines) {
            return None;
        }
        let relative = file.strip_prefix(root).ok()?.to_str()?;
        if git_ignores(root, relative) {
            return None;
        }
        Some(format!(
            "{relative} is {lines} lines. Outline it first: map_file from the codeglance MCP \
             server, or `codeglance file {relative}` in Bash. Then Read only the line range \
             you need with offset and limit."
        ))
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

/// A Read with no offset, or a Bash command that is one plain `cat` of
/// one file (after an optional `cd`), resolved against the event's cwd.
fn whole_read(event: &Value) -> Option<WholeRead> {
    let input = &event["tool_input"];
    let cwd = Path::new(event["cwd"].as_str().unwrap_or_default());
    match event["tool_name"].as_str()? {
        READ_TOOL if input["offset"].is_null() => Some(WholeRead {
            path: cwd.join(input["file_path"].as_str()?),
            limit: input["limit"].as_u64().map(|limit| limit as usize),
        }),
        BASH_TOOL => {
            let (dir, file) = cat_target(input["command"].as_str()?)?;
            Some(WholeRead {
                path: cwd.join(dir).join(file),
                limit: None,
            })
        }
        _ => None,
    }
}

/// `cat FILE`, `cd DIR && cat FILE` or `cd DIR; cat FILE`: the directory
/// (empty without a `cd`) and the file.
fn cat_target(command: &str) -> Option<(&str, &str)> {
    let command = command.trim();
    let (dir, rest) = match command.strip_prefix("cd ") {
        Some(after_cd) => {
            let (dir, rest) = after_cd
                .split_once("&&")
                .or_else(|| after_cd.split_once(';'))?;
            (dir.trim(), rest.trim())
        }
        None => ("", command),
    };
    if dir.contains(char::is_whitespace) || dir.contains(SHELL_SPECIAL) {
        return None;
    }
    match rest.split_whitespace().collect::<Vec<_>>()[..] {
        ["cat", file] if !file.starts_with('-') && !file.contains(SHELL_SPECIAL) => {
            Some((dir, file))
        }
        _ => None,
    }
}

/// An ignored file is one map_file refuses, so it is no way in.
fn git_ignores(root: &Path, relative: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["check-ignore", "-q", "--", relative])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cat_is_one_plain_cat_of_one_file() {
        assert_eq!(cat_target("cat a.ts"), Some(("", "a.ts")));
        assert_eq!(cat_target("  cat   src/a.ts "), Some(("", "src/a.ts")));
        assert_eq!(cat_target("cd /r && cat a.ts"), Some(("/r", "a.ts")));
        assert_eq!(cat_target("cd /r; cat a.ts"), Some(("/r", "a.ts")));
        for other in [
            "cat a.ts | head",
            "cat a.ts b.ts",
            "cat -n a.ts",
            "cat --version",
            "cat \"a.ts\"",
            "cat $F",
            "cat src/*.ts",
            "sed -n 1,20p a.ts",
            "cd /r && cat a.ts | grep x",
            "cd /r || cat a.ts",
            "cd $(pwd) && cat a.ts",
            "cd my dir && cat a.ts",
            "cat",
            "",
        ] {
            assert_eq!(cat_target(other), None, "{other}");
        }
    }

    #[test]
    fn a_read_from_its_start_is_whole_and_keeps_its_limit() {
        let event = |input: Value| json!({"tool_name": "Read", "cwd": "/r", "tool_input": input});
        assert_eq!(
            whole_read(&event(json!({"file_path": "/r/a.ts"}))),
            Some(WholeRead {
                path: "/r/a.ts".into(),
                limit: None
            })
        );
        assert_eq!(
            whole_read(&event(json!({"file_path": "a.ts", "limit": 40}))),
            Some(WholeRead {
                path: "/r/a.ts".into(),
                limit: Some(40)
            })
        );
        assert_eq!(
            whole_read(&event(json!({"file_path": "/r/a.ts", "offset": 1}))),
            None
        );
        assert_eq!(whole_read(&event(json!({}))), None);
        let grep = json!({"tool_name": "Grep", "tool_input": {"path": "/r/a.ts"}});
        assert_eq!(whole_read(&grep), None);
    }

    #[test]
    fn a_bash_cat_is_resolved_against_cwd_and_its_cd() {
        let bash = |command: &str| {
            whole_read(
                &json!({"tool_name": "Bash", "cwd": "/r", "tool_input": {"command": command}}),
            )
        };
        assert_eq!(bash("cat a.ts").unwrap().path, PathBuf::from("/r/a.ts"));
        assert_eq!(
            bash("cd sub && cat a.ts").unwrap().path,
            PathBuf::from("/r/sub/a.ts")
        );
        assert_eq!(
            bash("cd /x && cat a.ts").unwrap().path,
            PathBuf::from("/x/a.ts")
        );
        assert_eq!(bash("cat a.ts").unwrap().limit, None);
        assert_eq!(bash("ls"), None);
    }
}
