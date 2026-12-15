use super::*;
use crate::outline::{Outliner, Parsed};
use serde_json::json;
use std::path::Path;

/// An outliner that claims `.ts` files and always fails to outline them.
struct FailingOutliner;

impl Outliner for FailingOutliner {
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn supports(&self, path: &str) -> bool {
        path.ends_with(".ts")
    }
    fn read(&self, _source: &str) -> anyhow::Result<Parsed> {
        anyhow::bail!("parser failed")
    }
}

fn temp_repo_with(name: &str, bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    crate::hook::tests::mark_repository(dir.path());
    let file = dir.path().join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, bytes).unwrap();
    (dir, file)
}

/// A read of `file` by a session standing at its repository's top level.
fn read_event(file: &Path) -> Value {
    json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Read",
        "cwd": repository_of(file).unwrap(),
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
    assert!(guard.refusal(&event).is_some(), "the way past is used up");
    assert_eq!(guard.refusal(&other), None, "the other keeps its own");
    let mut third = event.clone();
    third["tool_input"]["limit"] = json!(400);
    assert_eq!(
        guard.verdict(&third),
        None,
        "two calls made again: the refusals are ignored, and with no outline it runs as asked"
    );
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
            "src/long.ts is {} lines. Outline it first: `map_file path=\"src/long.ts\"` from the \
             codeglance MCP server, or `codeglance file src/long.ts` in Bash. Then read only \
             the lines you need, from the outline's ranges: Read with offset and limit, or \
             `sed -n <first>,<last>p src/long.ts`; or definitions by name, several at once: \
             `read_symbol names=[\"<name>\"]`, or `codeglance read <name> <name>` in Bash.",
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
        reason.ends_with("`codeglance read <name> <name>` in Bash."),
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
        reason.ends_with("`codeglance read <name> <name>` in Bash."),
        "{reason}"
    );
}

fn bash_event(file: &Path, command: &str) -> Value {
    json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "cwd": repository_of(file).unwrap(),
        "transcript_path": "/t/abc.jsonl",
        "tool_input": {"command": command},
    })
}

/// A file refused, then read by a range, then asked for whole: the bet
/// that the outline would do was lost, and the whole read runs, by Read
/// and by Bash alike, also once the file changed and its outline with it.
#[test]
fn a_whole_read_after_a_refusal_and_a_range_of_the_file_runs() {
    let (_dir, file) = temp_repo_with("src/long.ts", &no_symbols());
    let sessions = tempfile::tempdir().unwrap();
    let guard = ReadGuard::standard().with_sessions(sessions.path().to_path_buf());
    let read = session_event(&file, Path::new("/t/abc.jsonl"));
    let cat = bash_event(&file, "cat src/long.ts");
    let less = bash_event(&file, "less src/long.ts");
    assert!(guard.refusal(&read).is_some());
    assert!(guard.refusal(&cat).is_some(), "not back for a range yet");
    let mut range = read.clone();
    range["tool_input"]["limit"] = json!(40);
    assert_eq!(guard.refusal(&range), None);
    assert_eq!(guard.refusal(&less), None, "by Bash");
    assert_eq!(guard.refusal(&less), None, "and again");
    assert_eq!(guard.refusal(&read), None, "by Read");
    std::fs::write(&file, [no_symbols(), b"// more\n".to_vec()].concat()).unwrap();
    assert_eq!(guard.refusal(&cat), None, "changed since");
}

#[test]
fn a_range_by_bash_loses_the_bet_too_and_one_of_another_file_does_not() {
    let (dir, file) = temp_repo_with("src/long.ts", &long_ts());
    let other = dir.path().join("src/other.ts");
    std::fs::write(&other, long_ts()).unwrap();
    let sessions = tempfile::tempdir().unwrap();
    let guard = ReadGuard::standard().with_sessions(sessions.path().to_path_buf());
    let cat = bash_event(&file, "cat src/long.ts src/other.ts");
    assert!(guard.refusal(&cat).is_some(), "both, no outline shown");
    assert_eq!(
        guard.refusal(&bash_event(&file, "sed -n 10,80p src/other.ts")),
        None
    );
    assert_eq!(guard.refusal(&bash_event(&file, "bat src/other.ts")), None);
    let most = format!("sed -n 1,{}p src/long.ts", LONG_FILE_LINES);
    assert!(
        guard.refusal(&bash_event(&file, &most)).is_some(),
        "no range of it was read, and most of the file is none: the bet holds"
    );
}
