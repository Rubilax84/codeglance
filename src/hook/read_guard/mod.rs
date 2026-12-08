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
//! "Outline first" is the rule, not "never whole": once the outline of a
//! file was shown to the context (by a refusal that carried it, or by
//! `codeglance file` or `map_file`), a whole read of that file runs while
//! it is unchanged. Files read together are judged as before.
//!
//! It only ever refuses or stays silent: whatever it cannot judge (another
//! tool, a range over a part of the file, a language without an outliner,
//! a file outside git or ignored by it, input it cannot parse) runs as
//! asked. A refused call made again right after runs, so a whole file an
//! agent needs is one call away; the outline still comes first.

mod call;
mod outlined;
mod reads;
mod source;
mod together;

pub(super) use outlined::{Outlined, record as record_outlines};
pub(super) use reads::{FileRead, READ_TOOL, only_file_reads};
pub(super) use source::{ignored_by_git, repository_of};
pub use together::TOGETHER_LINES;

use super::BASH_TOOL;
use super::board_memory::Memory;
use super::hatch::Hatch;
use crate::outline::Outliners;
use crate::outlines;
use crate::render;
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
/// The most lines of a file's outline carried in a refusal, plus one line
/// saying what was left out.
pub const OUTLINE_MAX_LINES: usize = 80;
/// Where the call refused last is kept.
const REFUSED_FILE: &str = "read-refused";
/// Said at the end of a refusal that can be made again.
const WAY_PAST: &str = "If you need the whole file, make this same call again and it runs.";

pub struct ReadGuard {
    outliners: Outliners,
    /// The folder sessions keep their own files in; without an absolute
    /// one a refusal has no way past it.
    sessions: PathBuf,
}

impl ReadGuard {
    pub fn new(outliners: Outliners) -> Self {
        ReadGuard {
            outliners,
            sessions: PathBuf::new(),
        }
    }

    /// The guard that lets a refused call made again run, keeping the
    /// refusal in `sessions`.
    pub fn with_sessions(mut self, sessions: PathBuf) -> Self {
        self.sessions = sessions;
        self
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
        let whole = tracked_whole(&reads);
        let long: Vec<&SourceRead> = whole
            .iter()
            .copied()
            .filter(|read| read.lines > LONG_FILE_LINES)
            .collect();
        let memory = self
            .sessions
            .is_absolute()
            .then(|| Memory::of(&self.sessions, event))
            .flatten();
        let outlined = memory.as_ref().map(Outlined::new);
        let unseen: Vec<&SourceRead> = long
            .iter()
            .copied()
            .filter(|read| !outlined.as_ref().is_some_and(|seen| seen.has(&read.file)))
            .collect();
        if unseen.is_empty() && !long.is_empty() {
            return None;
        }
        let long = unseen;
        let (refused, together) = match long.is_empty() {
            false => (long, false),
            true => (together::read_whole_together(whole)?, true),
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
        let message = format!(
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
        );
        let message = match &memory {
            Some(memory) => {
                let hatch = Hatch::new(memory, REFUSED_FILE);
                if hatch.take(event) {
                    return None;
                }
                hatch.open(event);
                format!("{message} {WAY_PAST}")
            }
            None => message,
        };
        let outline = match (together, refused.as_slice()) {
            (false, [one]) => self.outline_of(one, &names[0]),
            _ => None,
        };
        Some(match outline {
            Some(outline) => {
                if let (Some(seen), [one]) = (&outlined, refused.as_slice()) {
                    seen.add(std::slice::from_ref(&one.file));
                }
                format!("{message}\n\n{outline}")
            }
            None => message,
        })
    }

    /// The file's outline as `codeglance file <name>` prints it, capped to
    /// `OUTLINE_MAX_LINES` lines; `None` when the file has no symbols to show.
    fn outline_of(&self, read: &SourceRead, name: &str) -> Option<String> {
        let bytes = read.bytes()?;
        let outline = outlines::parse(&self.outliners, &read.relative, &bytes);
        if outline.symbols.is_empty() {
            return None;
        }
        Some(cap_outline(&render::file_outline(&outline), name))
    }
}

/// Keeps at most `OUTLINE_MAX_LINES` lines of `text`, naming how many were
/// left out when it was longer.
fn cap_outline(text: &str, name: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= OUTLINE_MAX_LINES {
        return text.to_owned();
    }
    let left = lines.len() - OUTLINE_MAX_LINES;
    let word = if left == 1 { "line" } else { "lines" };
    let mut kept = lines[..OUTLINE_MAX_LINES].join("\n");
    kept.push_str(&format!(
        "\n… {left} more {word}: `codeglance file {name}` prints all of it"
    ));
    kept
}

/// The reads of `reads` that take most of their file, those git ignores
/// left out. Git is asked once, each file once however often it is read,
/// and only when one of the reads is long or they are long together: what
/// no rule would refuse needs no answer. A file read twice still counts
/// twice in the lines together: the call prints it twice.
fn tracked_whole(reads: &[SourceRead]) -> Vec<&SourceRead> {
    let whole: Vec<&SourceRead> = reads.iter().filter(|read| read.takes_most()).collect();
    let judged =
        whole.iter().any(|read| read.lines > LONG_FILE_LINES) || together::too_many_lines(&whole);
    if !judged {
        return whole;
    }
    let ignored = ignored_by_git(whole.iter().map(|read| read.file.as_path()));
    whole
        .into_iter()
        .filter(|read| !ignored.contains(&read.file))
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::{Outliner, Symbol};

    /// An outliner that claims `.ts` files and always fails to outline them.
    struct FailingOutliner;

    impl Outliner for FailingOutliner {
        fn language(&self) -> &'static str {
            "typescript"
        }
        fn supports(&self, path: &str) -> bool {
            path.ends_with(".ts")
        }
        fn outline(&self, _source: &str) -> anyhow::Result<Vec<Symbol>> {
            anyhow::bail!("parser failed")
        }
    }

    fn temp_repo_with(name: &str, bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        let file = dir.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, bytes).unwrap();
        (dir, file)
    }

    fn read_event(file: &Path) -> Value {
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Read",
            "cwd": "/",
            "tool_input": {"file_path": file},
        })
    }

    fn session_event(file: &Path, transcript: &Path) -> Value {
        let mut event = read_event(file);
        event["transcript_path"] = json!(transcript);
        event
    }

    fn long_ts() -> Vec<u8> {
        "export const x = 1;\n"
            .repeat(LONG_FILE_LINES + 1)
            .into_bytes()
    }

    /// A long file the outliner finds nothing in: its refusal shows no outline.
    fn no_symbols() -> Vec<u8> {
        "// just a comment\n"
            .repeat(LONG_FILE_LINES + 1)
            .into_bytes()
    }

    #[test]
    fn a_refused_read_made_again_runs_once_and_is_then_refused_again() {
        let (_dir, file) = temp_repo_with("src/long.ts", &long_ts());
        let sessions = tempfile::tempdir().unwrap();
        let guard = ReadGuard::standard().with_sessions(sessions.path().to_path_buf());
        let event = session_event(&file, Path::new("/t/abc.jsonl"));
        let first = guard.refusal(&event).unwrap();
        assert!(first.contains(WAY_PAST), "{first}");
        assert!(first.contains("\n\n"), "the outline stays: {first}");
        assert!(first.find(WAY_PAST) < first.find("\n\n"));
        assert_eq!(guard.refusal(&event), None);
        assert_eq!(guard.refusal(&event), None, "its outline was shown");
    }

    #[test]
    fn the_way_past_of_a_file_with_no_outline_is_used_up_by_one_call() {
        let (_dir, file) = temp_repo_with("src/long.ts", &no_symbols());
        let sessions = tempfile::tempdir().unwrap();
        let guard = ReadGuard::standard().with_sessions(sessions.path().to_path_buf());
        let event = session_event(&file, Path::new("/t/abc.jsonl"));
        assert!(guard.refusal(&event).unwrap().contains(WAY_PAST));
        assert_eq!(guard.refusal(&event), None);
        assert!(guard.refusal(&event).is_some(), "the way past is used up");
    }

    #[test]
    fn reads_refused_together_each_keep_their_own_way_past() {
        let (_dir, file) = temp_repo_with("src/long.ts", &no_symbols());
        let sessions = tempfile::tempdir().unwrap();
        let guard = ReadGuard::standard().with_sessions(sessions.path().to_path_buf());
        let event = session_event(&file, Path::new("/t/abc.jsonl"));
        let mut other = event.clone();
        other["tool_input"]["limit"] = json!(500);
        assert!(guard.refusal(&event).is_some());
        assert!(guard.refusal(&other).is_some());
        assert_eq!(guard.refusal(&event), None, "one refused before another");
        assert_eq!(guard.refusal(&other), None);
        assert!(guard.refusal(&event).is_some(), "the way past is used up");
    }

    #[test]
    fn without_a_sessions_folder_the_refusal_has_no_way_past() {
        let (_dir, file) = temp_repo_with("src/long.ts", &long_ts());
        let event = session_event(&file, Path::new("/t/abc.jsonl"));
        for guard in [
            ReadGuard::standard(),
            ReadGuard::standard().with_sessions("relative".into()),
        ] {
            let first = guard.refusal(&event).unwrap();
            assert!(!first.contains(WAY_PAST), "{first}");
            assert!(guard.refusal(&event).is_some());
        }
        let sessions = tempfile::tempdir().unwrap();
        let guard = ReadGuard::standard().with_sessions(sessions.path().to_path_buf());
        let no_transcript = read_event(&file);
        let first = guard.refusal(&no_transcript).unwrap();
        assert!(!first.contains(WAY_PAST), "{first}");
        assert!(guard.refusal(&no_transcript).is_some());
    }

    #[test]
    fn a_failing_outliner_keeps_the_refusal_without_an_outline() {
        let body = "export const x = 1;\n".repeat(LONG_FILE_LINES + 1);
        let (_dir, file) = temp_repo_with("src/long.ts", body.as_bytes());
        let guard = ReadGuard::new(Outliners::new(vec![Box::new(FailingOutliner)]));
        let reason = guard.refusal(&read_event(&file)).unwrap();
        assert_eq!(
            reason,
            format!(
                "src/long.ts is {} lines. Outline it first: map_file from the codeglance MCP \
                 server, or `codeglance file src/long.ts` in Bash. Then read only the line range \
                 you need (Read with offset and limit, or sed -n), or one definition by its name \
                 with read_symbol (`codeglance read <name>`).",
                LONG_FILE_LINES + 1
            )
        );
    }

    #[test]
    fn a_binary_file_keeps_the_refusal_without_an_outline() {
        let mut bytes = b"\0".to_vec();
        bytes.extend_from_slice(&b"export const x = 1;\n".repeat(LONG_FILE_LINES + 1));
        let (_dir, file) = temp_repo_with("src/bin.ts", &bytes);
        let reason = ReadGuard::standard().refusal(&read_event(&file)).unwrap();
        assert!(!reason.contains("\n\n"), "{reason}");
        assert!(
            reason.ends_with("read_symbol (`codeglance read <name>`)."),
            "{reason}"
        );
    }

    #[test]
    fn a_file_with_no_symbols_keeps_the_refusal_without_an_outline() {
        let body = "// just a comment\n".repeat(LONG_FILE_LINES + 1);
        let (_dir, file) = temp_repo_with("src/comments.ts", body.as_bytes());
        let reason = ReadGuard::standard().refusal(&read_event(&file)).unwrap();
        assert!(!reason.contains("\n\n"), "{reason}");
        assert!(
            reason.ends_with("read_symbol (`codeglance read <name>`)."),
            "{reason}"
        );
    }
}

#[cfg(test)]
mod outlined_tests;
