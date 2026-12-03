//! `PreToolUse`: a long source file read whole is refused, and the refusal
//! names the outline as the way in. Hooks run in subagents too, where a
//! line in the prompt asking for the outline first does not reach and a
//! deferred tool goes unseen.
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
/// Characters that make a piece of a command more than a plain `cat` of
/// files: quoting, expansion, redirection, a pipe (whose output is filtered,
/// so not the whole file) or a background job.
const SHELL_SPECIAL: &[char] = &[
    '|', '&', ';', '<', '>', '$', '`', '*', '?', '(', ')', '"', '\'', '\\',
];
/// What joins the commands of one Bash call, in the order they are split.
const SEPARATORS: &[&str] = &["&&", "||", ";", "\n"];
/// A heredoc's body is text, not commands, and splitting it would read it as them.
const HEREDOC: &str = "<<";

/// What a tool call is about to read from its start: the file, and the
/// number of lines it stops at, if it gave one.
#[derive(Debug, PartialEq, Eq)]
struct WholeRead {
    path: PathBuf,
    limit: Option<usize>,
}

/// A file that is too long to read whole, as the agent should name it.
struct LongFile {
    relative: String,
    lines: usize,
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
        let long: Vec<LongFile> = whole_reads(event)
            .iter()
            .filter_map(|read| self.long_file(read))
            .collect();
        let first = &long.first()?.relative;
        let files: Vec<String> = long
            .iter()
            .map(|file| format!("{} is {} lines", file.relative, file.lines))
            .collect();
        Some(format!(
            "{}. Outline it first: map_file from the codeglance MCP server, or \
             `codeglance file {first}` in Bash. Then read only the line range you need \
             (Read with offset and limit, or sed -n), or one definition by its name with \
             read_symbol (`codeglance read <name>`), and run the rest of the command \
             without reading the whole file.",
            files.join(", ")
        ))
    }

    /// `read` when it would take in a file map_file outlines that is longer
    /// than `LONG_FILE_LINES`.
    fn long_file(&self, read: &WholeRead) -> Option<LongFile> {
        self.outliners.for_path(read.path.to_str()?)?;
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
        Some(LongFile {
            relative: relative.to_owned(),
            lines,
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

/// A Read with no offset, or every file a Bash command `cat`s whole,
/// resolved against the event's cwd.
fn whole_reads(event: &Value) -> Vec<WholeRead> {
    let input = &event["tool_input"];
    let cwd = Path::new(event["cwd"].as_str().unwrap_or_default());
    match (
        event["tool_name"].as_str(),
        input["file_path"].as_str(),
        input["command"].as_str(),
    ) {
        (Some(READ_TOOL), Some(file), _) if input["offset"].is_null() => vec![WholeRead {
            path: cwd.join(file),
            limit: input["limit"].as_u64().map(|limit| limit as usize),
        }],
        (Some(BASH_TOOL), _, Some(command)) => cat_targets(command)
            .into_iter()
            .map(|path| WholeRead {
                path: cwd.join(path),
                limit: None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The files the commands of `command` print whole with a plain `cat`, each
/// under the directories its earlier plain `cd`s moved to. A piece with a
/// pipe, a redirect or quoting is not judged, nor is anything after a `cd`
/// it cannot follow, nor a command with a heredoc.
fn cat_targets(command: &str) -> Vec<PathBuf> {
    if command.contains(HEREDOC) {
        return Vec::new();
    }
    let mut dir = PathBuf::new();
    let mut targets = Vec::new();
    for piece in pieces(command) {
        let words: Vec<&str> = piece.split_whitespace().collect();
        let plain = !piece.contains(SHELL_SPECIAL);
        match words[..] {
            ["cd", to] if plain && to != "-" => dir.push(to),
            ["cd", ..] => break,
            ["cat", ref files @ ..] if plain && files.iter().all(|f| !f.starts_with('-')) => {
                targets.extend(files.iter().map(|file| dir.join(file)));
            }
            _ => {}
        }
    }
    targets
}

/// `command` cut at every separator. A separator inside quotes cuts too, but
/// leaves a quote in both pieces, so neither is judged.
fn pieces(command: &str) -> Vec<&str> {
    SEPARATORS.iter().fold(vec![command], |pieces, separator| {
        pieces
            .into_iter()
            .flat_map(|piece| piece.split(separator))
            .collect()
    })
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

    fn targets(command: &str) -> Vec<String> {
        cat_targets(command)
            .iter()
            .map(|path| path.to_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn every_plain_cat_of_a_compound_command_is_found() {
        assert_eq!(targets("cat a.ts"), ["a.ts"]);
        assert_eq!(targets("  cat   src/a.ts "), ["src/a.ts"]);
        assert_eq!(targets("cat a.ts b.ts"), ["a.ts", "b.ts"]);
        assert_eq!(
            targets("cat REVIEW.md; grep -n x CLAUDE.md | head; cat a.ts"),
            ["REVIEW.md", "a.ts"]
        );
        assert_eq!(targets("ls && cat a.ts\ncat b.ts"), ["a.ts", "b.ts"]);
        assert_eq!(targets("false || cat a.ts"), ["a.ts"]);
    }

    #[test]
    fn a_cat_is_found_under_the_cds_before_it() {
        assert_eq!(targets("cd /r && cat a.ts"), ["/r/a.ts"]);
        assert_eq!(targets("cd /r; cat a.ts"), ["/r/a.ts"]);
        assert_eq!(
            targets("cd src && cat a.ts; cd lib && cat b.ts"),
            ["src/a.ts", "src/lib/b.ts"]
        );
        assert_eq!(targets("cat a.ts; cd /x; cat b.ts"), ["a.ts", "/x/b.ts"]);
        for lost in [
            "cd $(pwd) && cat a.ts",
            "cd my dir && cat a.ts",
            "cd - && cat a.ts",
            "cd && cat a.ts",
        ] {
            assert!(targets(lost).is_empty(), "{lost}");
        }
        assert_eq!(
            targets("cat a.ts; cd \"x\"; cat b.ts"),
            ["a.ts"],
            "nothing after a lost cd"
        );
    }

    #[test]
    fn a_piece_that_is_more_than_a_plain_cat_is_not_judged() {
        for other in [
            "cat a.ts | head",
            "cat -n a.ts",
            "cat --version",
            "cat a.ts -",
            "cat \"a.ts\"",
            "cat 'a.ts'",
            "cat $F",
            "cat src/*.ts",
            "cat a.ts > b.ts",
            "cat < a.ts",
            "cat a.ts &",
            "sed -n 1,20p a.ts",
            "echo \"x; cat a.ts\"",
            "echo 'x && cat a.ts'",
            "python3 - <<'EOF'\ncat a.ts\nEOF",
            "cat",
            "",
        ] {
            assert!(targets(other).is_empty(), "{other}");
        }
    }

    #[test]
    fn a_read_from_its_start_is_whole_and_keeps_its_limit() {
        let event = |input: Value| json!({"tool_name": "Read", "cwd": "/r", "tool_input": input});
        assert_eq!(
            whole_reads(&event(json!({"file_path": "/r/a.ts"}))),
            [WholeRead {
                path: "/r/a.ts".into(),
                limit: None
            }]
        );
        assert_eq!(
            whole_reads(&event(json!({"file_path": "a.ts", "limit": 40}))),
            [WholeRead {
                path: "/r/a.ts".into(),
                limit: Some(40)
            }]
        );
        assert!(whole_reads(&event(json!({"file_path": "/r/a.ts", "offset": 1}))).is_empty());
        assert!(whole_reads(&event(json!({}))).is_empty());
        let grep = json!({"tool_name": "Grep", "tool_input": {"path": "/r/a.ts"}});
        assert!(whole_reads(&grep).is_empty());
    }

    #[test]
    fn a_bash_cat_is_resolved_against_cwd() {
        let bash = |command: &str| {
            whole_reads(
                &json!({"tool_name": "Bash", "cwd": "/r", "tool_input": {"command": command}}),
            )
        };
        assert_eq!(
            bash("cd sub && cat a.ts; cat /x/b.ts"),
            [
                WholeRead {
                    path: "/r/sub/a.ts".into(),
                    limit: None
                },
                WholeRead {
                    path: "/x/b.ts".into(),
                    limit: None
                },
            ]
        );
        assert!(bash("ls").is_empty());
    }
}
