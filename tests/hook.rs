mod support;

use codeglance::board::{BOARDS_DIR, Board, Seat, now as board_now};
use codeglance::hook::{
    LONG_FILE_LINES, MOST_OF_A_FILE_PERCENT, OUTLINE_MAX_LINES, RESEND_LIMIT, TOGETHER_LINES,
};
use codeglance::tools::{OTHER_CODE_READ_BYTES, OTHER_CODE_READ_FILES};
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use support::TempRepo;

/// What the hook prints for `event`, after checking it exits 0.
fn hook(event: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "a hook never fails the call");
    String::from_utf8(out.stdout).unwrap()
}

fn read(path: &Path, extra: Value) -> String {
    let mut input = json!({"file_path": path});
    input
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    hook(&json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": "/", "tool_input": input}).to_string())
}

fn bash(cwd: &Path, command: &str) -> String {
    hook(&json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": cwd, "tool_input": {"command": command}}).to_string())
}

fn source(lines: usize) -> String {
    (0..lines)
        .map(|n| format!("export const c{n} = {n};\n"))
        .collect()
}

/// The reason, when the hook refused.
fn refused(out: &str) -> Option<String> {
    if out.is_empty() {
        return None;
    }
    let answer: Value = serde_json::from_str(out).unwrap();
    let decision = &answer["hookSpecificOutput"];
    assert_eq!(decision["hookEventName"], "PreToolUse");
    assert_eq!(decision["permissionDecision"], "deny");
    Some(
        decision["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}

#[test]
fn a_long_source_file_read_whole_is_refused_with_its_outline_as_the_way_in() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let reason = refused(&read(&repo.root().join("src/long.ts"), json!({}))).unwrap();
    assert!(reason.starts_with("src/long.ts is 151 lines."), "{reason}");
    assert!(reason.contains("map_file"), "{reason}");
    assert!(reason.contains("`codeglance file src/long.ts`"), "{reason}");
    assert!(reason.contains("offset and limit"), "{reason}");
    assert!(!reason.contains("the rest of the command"), "{reason}");
}

#[test]
fn a_file_up_to_the_limit_or_a_range_over_a_part_of_it_runs() {
    let repo = TempRepo::new();
    repo.write("short.ts", &source(LONG_FILE_LINES))
        .write("long.ts", &source(LONG_FILE_LINES + 50));
    let long = repo.root().join("long.ts");
    assert_eq!(
        refused(&read(&repo.root().join("short.ts"), json!({}))),
        None
    );
    assert_eq!(
        refused(&read(&long, json!({"offset": 120, "limit": 40}))),
        None
    );
    assert_eq!(
        refused(&read(&long, json!({"limit": 159}))),
        None,
        "leaves more than a fifth unread"
    );
    assert_eq!(
        refused(&read(&long, json!({"offset": 42}))),
        None,
        "the rest from line 42 is 159 lines"
    );
    assert_eq!(refused(&bash(repo.root(), "sed -n 1,159p long.ts")), None);
}

/// An agent refused once reads the file through a range that covers it:
/// that is the same read, so it is refused the same way.
#[test]
fn a_range_over_most_of_a_long_file_is_refused_like_a_whole_read() {
    let repo = TempRepo::new();
    repo.write("long.ts", &source(LONG_FILE_LINES + 50));
    let long = repo.root().join("long.ts");
    assert_eq!(MOST_OF_A_FILE_PERCENT, 80, "the cases below are its edge");
    let reason = refused(&read(&long, json!({"offset": 1, "limit": 200}))).unwrap();
    assert!(
        reason.starts_with("lines 1-200 of long.ts are most of its 200 lines."),
        "{reason}"
    );
    assert!(reason.contains("`codeglance file long.ts`"), "{reason}");
    let reason = refused(&read(&long, json!({"limit": 160}))).unwrap();
    assert!(
        reason.starts_with("lines 1-160 of long.ts are most of its 200 lines."),
        "{reason}"
    );
    let reason = refused(&read(&long, json!({"offset": 41}))).unwrap();
    assert!(
        reason.starts_with("lines 41-200 of long.ts are most of its 200 lines."),
        "{reason}"
    );
    let reason = refused(&read(&long, json!({"offset": 30, "limit": 999}))).unwrap();
    assert!(reason.starts_with("lines 30-200 of long.ts"), "{reason}");
    let reason = refused(&read(&long, json!({"limit": 200}))).unwrap();
    assert!(reason.starts_with("lines 1-200 of long.ts"), "{reason}");
    let reason = refused(&bash(repo.root(), "git status; sed -n 1,160p long.ts")).unwrap();
    assert!(
        reason.starts_with("lines 1-160 of long.ts are most of its 200 lines."),
        "{reason}"
    );
    assert!(reason.contains("run the rest of the command"), "{reason}");
}

#[test]
fn only_files_codeglance_outlines_are_refused() {
    let repo = TempRepo::new();
    let long = source(LONG_FILE_LINES * 2);
    repo.write("a.rb", &long)
        .write("a.md", &long)
        .write("a.py", &long)
        .write("a.mjs", &long)
        .write("a.tsx", &long);
    assert_eq!(refused(&read(&repo.root().join("a.rb"), json!({}))), None);
    assert_eq!(refused(&read(&repo.root().join("a.md"), json!({}))), None);
    assert!(refused(&read(&repo.root().join("a.py"), json!({}))).is_some());
    assert!(refused(&read(&repo.root().join("a.mjs"), json!({}))).is_some());
    assert!(refused(&read(&repo.root().join("a.tsx"), json!({}))).is_some());
}

#[test]
fn a_file_map_file_would_not_outline_runs() {
    let repo = TempRepo::new();
    repo.write(".gitignore", "dist/\n")
        .write("dist/bundle.js", &source(LONG_FILE_LINES * 2))
        .write("big.js", &"x".repeat(1024 * 1024 + 1).replace("xx", "x\n"));
    assert_eq!(
        refused(&read(&repo.root().join("dist/bundle.js"), json!({}))),
        None,
        "ignored"
    );
    assert_eq!(
        refused(&read(&repo.root().join("big.js"), json!({}))),
        None,
        "past 1 MiB"
    );
    assert_eq!(
        refused(&read(&repo.root().join("missing.ts"), json!({}))),
        None
    );
    assert_eq!(refused(&read(repo.root(), json!({}))), None, "a directory");
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("a.ts"), source(LONG_FILE_LINES * 2)).unwrap();
    assert_eq!(
        refused(&read(&outside.path().join("a.ts"), json!({}))),
        None,
        "no git"
    );
}

#[test]
fn a_relative_path_or_a_symlinked_root_is_judged_from_the_real_file() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let relative = hook(
        &json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": repo.root().join("src"), "tool_input": {"file_path": "long.ts"}})
            .to_string(),
    );
    assert!(refused(&relative).unwrap().starts_with("src/long.ts is"));
    let aliased = read(&repo.made_at().join("src/long.ts"), json!({}));
    assert!(refused(&aliased).unwrap().starts_with("src/long.ts is"));
}

/// map_file never follows a link, so a link to a file outside the
/// repository is no way in.
#[cfg(unix)]
#[test]
fn a_link_is_judged_by_the_file_it_points_to() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("long.ts");
    std::fs::write(&target, source(LONG_FILE_LINES + 1)).unwrap();
    std::os::unix::fs::symlink(&target, repo.root().join("out.ts")).unwrap();
    std::os::unix::fs::symlink(repo.root().join("src/long.ts"), repo.root().join("in.ts")).unwrap();
    assert_eq!(refused(&read(&repo.root().join("out.ts"), json!({}))), None);
    let inside = refused(&read(&repo.root().join("in.ts"), json!({}))).unwrap();
    assert!(inside.starts_with("src/long.ts is"), "{inside}");
}

#[test]
fn a_plain_cat_is_refused_like_a_read_and_anything_more_runs() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let reason = refused(&bash(repo.root(), "cat src/long.ts")).unwrap();
    assert!(
        reason.contains("`codeglance read <name>`), and run the rest of the command"),
        "{reason}"
    );
    assert!(
        refused(&bash(
            Path::new("/"),
            &format!("cd {} && cat src/long.ts", repo.root().display())
        ))
        .is_some()
    );
    assert_eq!(
        refused(&bash(repo.root(), "cat src/long.ts | head -20")),
        None
    );
    assert_eq!(
        refused(&bash(repo.root(), "sed -n 1,20p src/long.ts")),
        None
    );
}

#[test]
fn another_tool_or_input_that_is_not_an_event_runs() {
    let repo = TempRepo::new();
    repo.write("long.ts", &source(LONG_FILE_LINES + 1));
    let grep = json!({"hook_event_name": "PreToolUse", "tool_name": "Grep", "cwd": repo.root(), "tool_input": {"path": repo.root().join("long.ts")}});
    assert_eq!(hook(&grep.to_string()), "");
    assert_eq!(hook("not json"), "");
    assert_eq!(hook(""), "");
    assert_eq!(hook("{}"), "");
    let unnamed = json!({"tool_name": "Read", "cwd": "/", "tool_input": {"file_path": repo.root().join("long.ts")}});
    assert_eq!(hook(&unnamed.to_string()), "", "an event without its name");
    let other = json!({"hook_event_name": "PostToolUse", "tool_name": "Read", "cwd": "/", "tool_input": {"file_path": repo.root().join("long.ts")}});
    assert_eq!(hook(&other.to_string()), "", "another event");
}

/// Agents chain their reads into one call: each plain cat in it is judged.
#[test]
fn a_long_file_cat_anywhere_in_a_compound_command_is_refused_by_name() {
    let repo = TempRepo::new();
    repo.write("REVIEW.md", &source(LONG_FILE_LINES * 2))
        .write("src/short.ts", &source(10))
        .write("src/long.ts", &source(LONG_FILE_LINES + 1))
        .write("src/lib/other.ts", &source(LONG_FILE_LINES + 9));
    let reason = refused(&bash(
        repo.root(),
        "cat REVIEW.md; grep -n x src/short.ts | head; cd src && cat short.ts long.ts",
    ))
    .unwrap();
    assert!(reason.starts_with("src/long.ts is 151 lines."), "{reason}");
    let reason = refused(&bash(
        repo.root(),
        "cd src; cat long.ts; cd lib && cat other.ts",
    ))
    .unwrap();
    assert!(
        reason.starts_with("src/long.ts is 151 lines, src/lib/other.ts is 159 lines."),
        "{reason}"
    );
    assert!(reason.contains("`codeglance file src/long.ts`"), "{reason}");
    assert!(
        !reason.contains("\n\n"),
        "several long files refused together carry no outline: {reason}"
    );
    assert_eq!(
        refused(&bash(
            repo.root(),
            "cat REVIEW.md src/short.ts; sed -n 1,40p src/long.ts"
        )),
        None
    );
}

#[test]
fn a_single_file_refusal_carries_its_outline_as_file_prints_it() {
    let repo = TempRepo::new();
    let mut body = String::from("export class Cart {\n  total() {\n    return 1;\n  }\n}\n");
    for n in 0..LONG_FILE_LINES {
        body.push_str(&format!("// line {n}\n"));
    }
    body.push_str("export function checkout() {}\n");
    repo.write("src/cart.ts", &body).commit();

    let printed = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["file", "src/cart.ts"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(printed.status.success());
    let expected_outline = String::from_utf8(printed.stdout).unwrap();
    let expected_outline = expected_outline.trim_end();

    let reason = refused(&read(&repo.root().join("src/cart.ts"), json!({}))).unwrap();
    let (message, outline) = reason.split_once("\n\n").expect("outline appended");
    assert!(
        message.starts_with(&format!("src/cart.ts is {} lines.", LONG_FILE_LINES + 6)),
        "{message}"
    );
    assert!(
        message.ends_with("read_symbol (`codeglance read <name>`)."),
        "{message}"
    );
    assert_eq!(outline, expected_outline);

    let bash_reason = refused(&bash(repo.root(), "cat src/cart.ts")).unwrap();
    let (bash_message, bash_outline) = bash_reason.split_once("\n\n").expect("outline in Bash too");
    assert!(
        bash_message.ends_with("and run the rest of the command without reading the whole file."),
        "{bash_message}"
    );
    assert_eq!(bash_outline, expected_outline);
}

#[test]
fn a_long_outline_in_a_refusal_is_capped_with_the_count_left_out() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let mut exact = source(OUTLINE_MAX_LINES - 1);
    exact.push_str(&"// pad\n".repeat(LONG_FILE_LINES));
    repo.write("src/exact.ts", &exact);
    let mut one_over = source(OUTLINE_MAX_LINES);
    one_over.push_str(&"// pad\n".repeat(LONG_FILE_LINES));
    repo.write("src/one_over.ts", &one_over);

    let reason = refused(&read(&repo.root().join("src/long.ts"), json!({}))).unwrap();
    let (_, outline) = reason.split_once("\n\n").expect("outline appended");
    let lines: Vec<&str> = outline.lines().collect();
    let left = (LONG_FILE_LINES + 2) - OUTLINE_MAX_LINES;
    assert_eq!(lines.len(), OUTLINE_MAX_LINES + 1, "{outline}");
    assert_eq!(lines[0], "export const c0 L1-1");
    assert_eq!(
        lines[OUTLINE_MAX_LINES - 1],
        format!(
            "export const c{} L{n}-{n}",
            OUTLINE_MAX_LINES - 1,
            n = OUTLINE_MAX_LINES
        )
    );
    assert_eq!(
        lines[OUTLINE_MAX_LINES],
        format!("… {left} more lines: `codeglance file src/long.ts` prints all of it")
    );

    let exact_reason = refused(&read(&repo.root().join("src/exact.ts"), json!({}))).unwrap();
    let (_, exact_outline) = exact_reason.split_once("\n\n").expect("outline appended");
    let exact_lines: Vec<&str> = exact_outline.lines().collect();
    assert_eq!(exact_lines.len(), OUTLINE_MAX_LINES, "{exact_outline}");
    assert!(
        !exact_outline.contains("prints all of it"),
        "at the cap nothing is left out: {exact_outline}"
    );

    let over_reason = refused(&read(&repo.root().join("src/one_over.ts"), json!({}))).unwrap();
    let (_, over_outline) = over_reason.split_once("\n\n").expect("outline appended");
    let over_lines: Vec<&str> = over_outline.lines().collect();
    assert_eq!(over_lines.len(), OUTLINE_MAX_LINES + 1, "{over_outline}");
    assert_eq!(
        over_lines[OUTLINE_MAX_LINES],
        "… 1 more line: `codeglance file src/one_over.ts` prints all of it"
    );
}

#[cfg(unix)]
#[test]
fn a_file_whose_outline_cannot_be_built_keeps_the_refusal_without_an_outline() {
    let repo = TempRepo::new();
    repo.write("src/plain.txt", &"a line\n".repeat(LONG_FILE_LINES + 1));
    std::os::unix::fs::symlink(
        repo.root().join("src/plain.txt"),
        repo.root().join("src/alias.ts"),
    )
    .unwrap();
    let reason = refused(&read(&repo.root().join("src/alias.ts"), json!({}))).unwrap();
    assert_eq!(
        reason,
        format!(
            "src/plain.txt is {} lines. Outline it first: map_file from the codeglance MCP \
             server, or `codeglance file src/plain.txt` in Bash. Then read only the line range \
             you need (Read with offset and limit, or sed -n), or one definition by its name \
             with read_symbol (`codeglance read <name>`).",
            LONG_FILE_LINES + 1
        )
    );
}

/// What the hook prints for `event` with `home` as the home directory: no
/// model there, and the vectors stay in it.
fn hook_at_home(event: &Value, home: &Path) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .env("HOME", home)
        .env_remove("CODEGLANCE_MODEL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

fn compacted_session(home: &Path, summary: Option<&str>) -> std::path::PathBuf {
    let slug = home.join(".claude/projects/-repo");
    std::fs::create_dir_all(&slug).unwrap();
    let mut lines = vec![
        json!({"type": "user", "timestamp": "2026-12-03T09:00:00Z", "message": {"content": "set up the review clone"}}),
        json!({"type": "assistant", "timestamp": "2026-12-03T09:01:00Z", "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "git clone --no-hardlinks ~/src/backend /tmp/review-clone"}}
        ]}}),
        json!({"type": "user", "timestamp": "2026-12-03T09:01:00Z", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "Cloning into '/tmp/review-clone'"}
        ]}}),
        json!({"type": "assistant", "timestamp": "2026-12-03T09:02:00Z", "message": {"content": [
            {"type": "text", "text": "Unrelated: the weather"}
        ]}}),
    ];
    if let Some(summary) = summary {
        lines.push(
            json!({"type": "user", "isCompactSummary": true, "message": {"content": summary}}),
        );
    }
    let file = slug.join("5e551on.jsonl");
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    std::fs::write(&file, text.join("\n")).unwrap();
    file
}

fn compact_event(transcript: &Path, source: &str) -> Value {
    json!({"hook_event_name": "SessionStart", "source": source, "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

fn post_compact(transcript: &Path, summary: &str) -> Value {
    json!({"hook_event_name": "PostCompact", "trigger": "manual", "compact_summary": summary, "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

fn prompt(transcript: &Path) -> Value {
    json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on", "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

fn tool_done(transcript: &Path) -> Value {
    json!({"hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_response": {}, "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

fn kept_summary(home: &Path) -> std::path::PathBuf {
    home.join(".cache/codeglance/sessions/5e551on/summary.txt")
}

/// The context `out` adds, answering the event named `event`.
fn added_context(out: &str, event: &str) -> String {
    let answer: Value = serde_json::from_str(out).unwrap();
    assert_eq!(answer["hookSpecificOutput"]["hookEventName"], event);
    answer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The summary of the compaction before, still the transcript's last when
/// the hooks of the next one run.
const BEFORE: &str = "1. Earlier:\n x\n2. Current Work:\n the weather\n3. Next Step:\n the weather";
const NOW: &str = "1. Primary Request:\n   the weather\n2. Current Work:\n   cloning the backend for review\n3. Next Step:\n   run the review in /tmp/review-clone";

#[test]
fn after_a_compaction_the_start_says_how_to_search_and_puts_back_nothing() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    let context = added_context(
        &hook_at_home(&compact_event(&transcript, "compact"), home.path()),
        "SessionStart",
    );
    let path = std::fs::canonicalize(&transcript).unwrap();
    assert!(
        context.contains(&format!("the whole session is in {}", path.display())),
        "{context}"
    );
    assert!(context.contains(&format!(
        "codeglance recall \"<what you need>\" --transcript {}",
        path.display()
    )));
    assert!(
        !context.contains("#") && !context.contains("weather"),
        "no entries from the summary before: {context}"
    );
}

/// What Claude Code does: SessionStart, then PostCompact with the new
/// summary, both while the transcript still ends with the summary before;
/// then the user's next prompt.
#[test]
fn the_new_summary_is_asked_about_at_the_next_prompt_once() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    hook_at_home(&compact_event(&transcript, "compact"), home.path());
    assert_eq!(
        hook_at_home(&post_compact(&transcript, NOW), home.path()),
        "",
        "PostCompact answers nothing"
    );
    assert_eq!(
        std::fs::read_to_string(kept_summary(home.path())).unwrap(),
        NOW
    );
    let context = added_context(
        &hook_at_home(&prompt(&transcript), home.path()),
        "UserPromptSubmit",
    );
    let path = std::fs::canonicalize(&transcript).unwrap();
    assert!(
        context.contains(&format!(
            "`codeglance recall --show <number> --transcript {}`",
            path.display()
        )),
        "{context}"
    );
    assert!(
        context.contains("#2  2026-12-03 09:01  Bash\ncommand: git clone --no-hardlinks"),
        "{context}"
    );
    assert_eq!(
        context.matches("#2  ").count(),
        1,
        "found by both sections, shown once"
    );
    assert!(
        !context.contains("the weather"),
        "neither the first section nor the summary before is asked about: {context}"
    );
    assert!(!kept_summary(home.path()).exists(), "taken");
    assert_eq!(hook_at_home(&prompt(&transcript), home.path()), "", "once");
    assert_eq!(hook_at_home(&tool_done(&transcript), home.path()), "");
}

/// A compaction in the middle of the work: the next thing to happen is a
/// tool call, not a prompt.
#[test]
fn after_a_compaction_mid_turn_the_first_tool_call_puts_back() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    hook_at_home(&post_compact(&transcript, NOW), home.path());
    let context = added_context(
        &hook_at_home(&tool_done(&transcript), home.path()),
        "PostToolUse",
    );
    assert!(context.contains("command: git clone"), "{context}");
    assert_eq!(hook_at_home(&prompt(&transcript), home.path()), "");
}

#[test]
fn a_subagent_or_a_file_that_is_no_transcript_leaves_the_summary_for_the_session() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), None);
    hook_at_home(&post_compact(&transcript, NOW), home.path());
    let mut subagent = tool_done(&transcript);
    subagent["agent_id"] = json!("a1b2");
    subagent["agent_type"] = json!("Explore");
    assert_eq!(hook_at_home(&subagent, home.path()), "");
    let outside = home.path().join("elsewhere");
    std::fs::create_dir_all(&outside).unwrap();
    let stray = outside.join("5e551on.jsonl");
    std::fs::copy(&transcript, &stray).unwrap();
    assert_eq!(hook_at_home(&prompt(&stray), home.path()), "");
    let no_path = json!({"hook_event_name": "UserPromptSubmit", "prompt": "x"});
    assert_eq!(hook_at_home(&no_path, home.path()), "");
    assert!(kept_summary(home.path()).exists(), "still kept");
    assert!(hook_at_home(&prompt(&transcript), home.path()).contains("git clone"));
}

#[test]
fn without_a_kept_summary_a_prompt_or_a_tool_call_adds_and_writes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(NOW));
    assert_eq!(hook_at_home(&prompt(&transcript), home.path()), "");
    assert_eq!(hook_at_home(&tool_done(&transcript), home.path()), "");
    assert!(!home.path().join(".cache").exists());
}

#[test]
fn a_summary_no_entry_matches_adds_nothing_and_is_used_up() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), None);
    hook_at_home(
        &post_compact(&transcript, "2. Work:\n zzzq\n3. Next:\n qqqz"),
        home.path(),
    );
    assert_eq!(hook_at_home(&prompt(&transcript), home.path()), "");
    assert!(!kept_summary(home.path()).exists());
}

#[test]
fn an_empty_summary_leaves_none_kept() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), None);
    hook_at_home(&post_compact(&transcript, NOW), home.path());
    hook_at_home(&post_compact(&transcript, ""), home.path());
    assert!(!kept_summary(home.path()).exists());
    assert_eq!(hook_at_home(&prompt(&transcript), home.path()), "");
}

#[test]
fn a_summary_for_a_file_that_is_no_transcript_is_not_kept() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), None);
    let stray = home.path().join("stray.jsonl");
    std::fs::copy(&transcript, &stray).unwrap();
    assert_eq!(
        hook_at_home(&post_compact(&stray, "2. Work:\n x"), home.path()),
        ""
    );
    let no_path = json!({"hook_event_name": "PostCompact", "compact_summary": "2. Work:\n x"});
    assert_eq!(hook_at_home(&no_path, home.path()), "");
    assert!(!home.path().join(".cache").exists(), "nothing written");
}

#[test]
fn any_other_start_or_a_file_that_is_no_transcript_adds_nothing() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some("2. Current Work:\n clone"));
    for source in ["startup", "resume", "clear"] {
        assert_eq!(
            hook_at_home(&compact_event(&transcript, source), home.path()),
            "",
            "{source}"
        );
    }
    let stray = home.path().join("stray.jsonl");
    std::fs::copy(&transcript, &stray).unwrap();
    assert_eq!(
        hook_at_home(&compact_event(&stray, "compact"), home.path()),
        ""
    );
    let no_path = json!({"hook_event_name": "SessionStart", "source": "compact"});
    assert_eq!(hook_at_home(&no_path, home.path()), "");
}

#[test]
fn what_comes_back_stays_within_its_budget() {
    let home = tempfile::tempdir().unwrap();
    let slug = home.path().join(".claude/projects/-repo");
    std::fs::create_dir_all(&slug).unwrap();
    let lines: Vec<Value> = (0..40)
        .map(|n| json!({"type": "user", "timestamp": "2026-12-03T09:00:00Z", "message": {"content": format!("deploy step {n} {}", "detail ".repeat(200))}}))
        .collect();
    let transcript = slug.join("5e551on.jsonl");
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    std::fs::write(&transcript, text.join("\n")).unwrap();
    hook_at_home(
        &post_compact(
            &transcript,
            "1. Work:\n deploy step detail\n2. Next:\n deploy detail",
        ),
        home.path(),
    );
    let context = added_context(
        &hook_at_home(&prompt(&transcript), home.path()),
        "UserPromptSubmit",
    );
    let first = context.find("\n\n#").unwrap();
    let entries = context[first..].chars().count();
    assert!(entries <= 4100, "{entries} characters of entries");
    assert!(
        context.matches("more characters").count() >= 1,
        "long entries are cut"
    );
}

#[test]
fn the_hook_after_a_compaction_prunes_old_sessions() {
    let home = tempfile::tempdir().unwrap();
    let days_ago = |name: &str, days: u64| {
        let dir = home.path().join(".cache/codeglance/sessions").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("terms.cgs"), [0u8; 4]).unwrap();
        let when =
            std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 60 * 60);
        for path in [dir.join("terms.cgs"), dir.clone()] {
            std::fs::File::open(path)
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        dir
    };
    let old = days_ago("old", 201);
    let half_year = days_ago("half-year", 190);
    let transcript = compacted_session(home.path(), None);
    hook_at_home(&compact_event(&transcript, "compact"), home.path());
    assert!(!old.exists());
    assert!(
        half_year.exists(),
        "a session within the half year keeps its words"
    );
}

/// Three files of a third of `TOGETHER_LINES` and one line more each, and
/// `src/d.ts` of `D_LINES`, whose `D_MOST` lines are most of it.
const D_LINES: usize = LONG_FILE_LINES;
const D_MOST: usize = D_LINES * MOST_OF_A_FILE_PERCENT / 100;

fn three_files() -> TempRepo {
    let repo = TempRepo::new();
    let third = TOGETHER_LINES / 3 + 1;
    repo.write(".gitignore", "vendor/\n")
        .write("src/a.ts", &source(third))
        .write("src/b.ts", &source(third))
        .write("src/c.ts", &source(third))
        .write("src/d.ts", &source(D_LINES))
        .write("vendor/v.ts", &source(third))
        .write("notes.md", &"a line\n".repeat(third))
        .commit();
    repo
}

#[test]
fn files_read_whole_in_one_call_are_refused_past_their_lines_together() {
    let repo = three_files();
    let third = TOGETHER_LINES / 3 + 1;
    let reason = refused(&bash(
        repo.root(),
        "cat src/a.ts src/b.ts src/c.ts; git status",
    ))
    .expect("three files over the lines together");
    assert_eq!(
        reason,
        format!(
            "src/a.ts ({third} lines), src/b.ts ({third} lines), src/c.ts ({third} lines) \
             are {} lines together, read whole. Outline them first: map_file from the \
             codeglance MCP server, or `codeglance file src/a.ts` in Bash. Then read only \
             the line range you need (Read with offset and limit, or sed -n), or one \
             definition by its name with read_symbol (`codeglance read <name>`), and run \
             the rest of the command without reading the whole file.",
            3 * third
        )
    );
    let reason = refused(&bash(repo.root(), "cat src/*.ts")).expect("a glob reads them too");
    assert!(
        reason.contains(&format!("are {} lines together", 3 * third + D_LINES)),
        "{reason}"
    );
    assert!(
        2 * third + D_MOST > TOGETHER_LINES,
        "the case below is over"
    );
    let reason = refused(&bash(
        repo.root(),
        &format!("sed -n 1,{D_MOST}p src/d.ts; cat src/b.ts src/c.ts"),
    ))
    .expect("a range over most of a file is a whole read");
    assert!(
        reason.contains(&format!("src/d.ts ({D_MOST} lines)")),
        "{reason}"
    );
}

#[test]
fn files_read_whole_together_up_to_the_limit_run() {
    let repo = three_files();
    let part = D_MOST - 1;
    for (command, why) in [
        (
            "cat src/a.ts src/b.ts",
            "two of them stay under the lines together",
        ),
        (
            &format!("sed -n 1,{part}p src/d.ts; cat src/b.ts src/c.ts") as &str,
            "a range over a part of a file is not a whole read",
        ),
        (
            "cat vendor/v.ts src/b.ts src/c.ts",
            "a file git ignores is not counted",
        ),
        (
            "cat notes.md src/b.ts src/c.ts",
            "nor is a file with no outline",
        ),
        (
            "cat src/a.ts src/b.ts | head -50",
            "nor a read cut short by a pipe",
        ),
    ] {
        assert_eq!(
            refused(&bash(repo.root(), command)),
            None,
            "{why}: {command}"
        );
    }
    let exact = TempRepo::new();
    exact
        .write("a.ts", &source(TOGETHER_LINES / 2))
        .write("b.ts", &source(TOGETHER_LINES - TOGETHER_LINES / 2))
        .write("c.ts", &source(1))
        .commit();
    assert_eq!(
        refused(&bash(exact.root(), "cat a.ts b.ts")),
        None,
        "exactly the lines together"
    );
    assert!(
        refused(&bash(exact.root(), "cat a.ts b.ts c.ts")).is_some(),
        "one line past them"
    );
    let one = TempRepo::new();
    one.write("a.ts", &source(LONG_FILE_LINES)).commit();
    assert!(
        refused(&bash(one.root(), "cat a.ts a.ts a.ts")).is_some(),
        "the same file read three times is printed three times"
    );
    assert_eq!(
        refused(&bash(one.root(), "cat a.ts")),
        None,
        "one file is judged alone"
    );
}

/// A repository with a class in a library and an ignored copy of it.
fn shop() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(".gitignore", "vendor/\n")
        .write(
            "libs/cart/src/cart.ts",
            "export class Cart {\n  total() {\n    return 1;\n  }\n}\n",
        )
        .write(
            "apps/shop/src/page.ts",
            "import { Cart } from 'cart';\nnew Cart();\n",
        )
        .write("vendor/cart.ts", "export class Cart {}\n")
        .write("src/lib.rs", "pub fn total() -> u32 {\n    1\n}\n")
        .commit();
    repo
}

#[test]
fn a_grep_for_where_a_name_is_defined_is_answered_with_the_definition() {
    let repo = shop();
    let reason = refused(&bash(
        repo.root(),
        r#"grep -rn "export class Cart" libs apps"#,
    ))
    .expect("refused with the answer");
    assert_eq!(
        reason,
        "codeglance knows where `Cart` is defined under libs, which this grep looks for:\n\
         libs/cart/src/cart.ts:1  class  Cart\n\
         Read those lines, or the source in one call with read_symbol (`codeglance read Cart`). \
         For every place it is used, grep the name alone."
    );
    let reason = refused(&bash(
        &repo.root().join("libs"),
        "cd cart && rg 'class\\s+Cart' src/cart.ts | head -3",
    ))
    .expect("from a subfolder, after a cd, into one file");
    assert!(
        reason.contains(&format!(
            "defined under libs/cart/src/cart.ts, which this grep looks for:\n\
             paths from {}:\nlibs/cart/src/cart.ts:1  class  Cart\n",
            repo.root().display()
        )),
        "{reason}"
    );
    let reason = refused(&bash(repo.root(), "grep -rn 'fn total' .")).expect("Rust too");
    assert!(
        reason.contains("\nsrc/lib.rs:1  function  total\n"),
        "{reason}"
    );
}

#[test]
fn a_grep_the_guard_cannot_answer_in_full_runs() {
    let repo = shop();
    let outside = tempfile::tempdir().unwrap();
    for (dir, command, why) in [
        (
            repo.root().to_path_buf(),
            "grep -rn 'Cart' .",
            "a use, not a definition",
        ),
        (
            repo.root().to_path_buf(),
            "grep -rn 'class Basket' .",
            "defined nowhere",
        ),
        (
            repo.root().to_path_buf(),
            "grep -rn 'type total' .",
            "a name defined, but not as the keyword says",
        ),
        (
            repo.root().to_path_buf(),
            "grep -rn --include='*.spec.ts' 'class Cart' .",
            "defined in none of the files searched",
        ),
        (
            repo.root().to_path_buf(),
            "grep -rn --exclude='*.spec.ts' 'class Cart' .",
            "a filter on the files it does not keep",
        ),
        (
            repo.root().to_path_buf(),
            "grep -rn 'class Car' .",
            "a prefix of a name is not its definition",
        ),
        (
            repo.root().to_path_buf(),
            "grep -rn 'class Cart' vendor",
            "a path git ignores",
        ),
        (
            repo.root().to_path_buf(),
            "grep -rn 'class Cart' gone",
            "a path that is not there",
        ),
        (
            repo.root().to_path_buf(),
            &format!("grep -rn 'class Cart' libs {}", outside.path().display()),
            "one path outside every repository",
        ),
        (
            outside.path().to_path_buf(),
            "grep -rn 'class Cart' .",
            "no repository at all",
        ),
        (
            repo.root().to_path_buf(),
            "grep -rn 'class Cart' . | wc -l; ls",
            "a grep piped on to something else, among other commands",
        ),
        (
            repo.root().to_path_buf(),
            "cd $X && grep -rn 'class Cart' .",
            "a grep after a cd it cannot follow",
        ),
    ] {
        assert_eq!(refused(&bash(&dir, command)), None, "{why}: {command}");
    }
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Grep", "cwd": repo.root(),
        "tool_input": {"pattern": "class Cart"}});
    assert_eq!(
        refused(&hook(&event.to_string())),
        None,
        "the Grep tool is not Bash"
    );
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Monitor", "cwd": repo.root(),
        "tool_input": {"command": "grep -rn 'class Cart' ."}});
    assert_eq!(
        refused(&hook(&event.to_string())),
        None,
        "nor is another tool with a command"
    );
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": "grep -rn 'class Cart' ."}});
    assert_eq!(
        refused(&hook(&event.to_string())),
        None,
        "an event without a cwd"
    );
}

/// Ruby defines classes too, and codeglance does not read it: the grep
/// runs where it would find more than the tools know, and only there.
#[test]
fn a_grep_where_another_language_names_it_runs() {
    let repo = shop();
    repo.write("server/models.rb", "class Cart\nend\n").commit();
    for path in [".", "server", "server/models.rb"] {
        let out = bash(repo.root(), &format!("grep -rn 'class Cart' {path}"));
        assert_eq!(refused(&out), None, "{path}");
    }
    let reason =
        refused(&bash(repo.root(), "grep -rn 'class Cart' libs")).expect("no Ruby under libs");
    assert!(
        reason.contains("libs/cart/src/cart.ts:1  class  Cart"),
        "{reason}"
    );
}

/// One path where only a grep can tell stops the whole answer: the
/// definitions from the other paths alone would hide the one there.
#[test]
fn another_language_naming_it_at_one_path_of_several_runs() {
    let repo = shop();
    repo.write("server/models.rb", "class Cart\nend\n").commit();
    for command in [
        "grep -rn 'class Cart' libs server",
        "grep -rn 'class Cart' server libs",
    ] {
        assert_eq!(refused(&bash(repo.root(), command)), None, "{command}");
    }
}

/// Source in a language codeglance does not outline that never names the
/// definition cannot hold it: the grep is answered from the rest.
#[test]
fn another_language_that_does_not_name_it_is_no_reason_to_run() {
    let repo = shop();
    repo.write("server/models.rb", "class Basket\nend\n")
        .write("ios/App.swift", "struct App {}\n")
        .commit();
    for command in [
        "grep -rn 'class Cart' .",
        "grep -rn 'class Cart' libs server ios",
    ] {
        let reason = refused(&bash(repo.root(), command)).expect(command);
        assert!(
            reason.contains("libs/cart/src/cart.ts:1  class  Cart"),
            "{reason}"
        );
    }
    assert_eq!(
        refused(&bash(repo.root(), "grep -rn 'class Basket' .")),
        None,
        "the Ruby file names Basket"
    );
}

/// Reading every file of another language could cost more than the grep:
/// past the files or the bytes it reads, the grep runs.
#[test]
fn too_much_other_code_to_read_runs() {
    let many = shop();
    for n in 0..=OTHER_CODE_READ_FILES {
        many.write(&format!("server/m{n}.rb"), "x = 1\n");
    }
    many.commit();
    assert_eq!(refused(&bash(many.root(), "grep -rn 'class Cart' .")), None);
    std::fs::remove_file(many.root().join("server/m0.rb")).unwrap();
    many.git(&["add", "-A"]);
    many.commit();
    assert!(
        refused(&bash(many.root(), "grep -rn 'class Cart' .")).is_some(),
        "as many files as it reads"
    );
    let big = shop();
    let half = "x = 1\n".repeat((OTHER_CODE_READ_BYTES / 2 / 6) as usize + 1);
    big.write("server/a.rb", &half).commit();
    assert!(
        refused(&bash(big.root(), "grep -rn 'class Cart' .")).is_some(),
        "half the bytes it reads"
    );
    big.write("server/b.rb", &half).commit();
    assert_eq!(refused(&bash(big.root(), "grep -rn 'class Cart' .")), None);
}

/// A file it cannot read may hold anything.
#[test]
fn other_code_it_cannot_read_runs() {
    use std::os::unix::fs::PermissionsExt;
    let repo = shop();
    repo.write("server/closed.rb", "x = 1\n").commit();
    let closed = repo.root().join("server/closed.rb");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let whole = refused(&bash(repo.root(), "grep -rn 'class Cart' ."));
    let libs = refused(&bash(repo.root(), "grep -rn 'class Cart' libs"));
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(whole, None);
    assert!(libs.is_some());
    assert!(
        refused(&bash(repo.root(), "grep -rn 'class Cart' .")).is_some(),
        "readable again"
    );
}

/// A filter that names the files searched narrows the answer to them, and
/// keeps another language out when it is not among them.
#[test]
fn a_filter_naming_the_files_narrows_the_answer() {
    let repo = shop();
    repo.write("server/models.swift", "class Cart {}\n")
        .write("libs/cart/src/cart.spec.ts", "class Cart {}\n")
        .commit();
    for command in [
        "grep -rn --include='*.ts' 'class Cart' .",
        "rg -n -g '*.ts' 'class Cart'",
        "rg -n --type ts 'class Cart'",
    ] {
        let reason = refused(&bash(repo.root(), command)).expect(command);
        assert!(
            reason.contains("libs/cart/src/cart.ts:1  class  Cart"),
            "{reason}"
        );
        assert!(reason.contains("libs/cart/src/cart.spec.ts:1"), "{reason}");
    }
    let reason = refused(&bash(
        repo.root(),
        "grep -rn --include='*.spec.ts' 'class Cart' .",
    ))
    .expect("the spec only");
    assert!(reason.contains("cart.spec.ts:1"), "{reason}");
    assert!(!reason.contains("libs/cart/src/cart.ts:"), "{reason}");
    for command in [
        "grep -rn --include='*.swift' 'class Cart' .",
        "rg -n -t swift 'class Cart'",
        "rg -n -g '*.ts' -g '*.swift' 'class Cart'",
    ] {
        assert_eq!(refused(&bash(repo.root(), command)), None, "{command}");
    }
}

/// Choices that look for one name are answered as one search.
#[test]
fn an_alternation_of_one_name_is_answered() {
    let repo = shop();
    repo.write("libs/cart/src/money.ts", "export const total = 1;\n")
        .commit();
    let reason = refused(&bash(
        repo.root(),
        r#"grep -rn "export function total\|export const total" libs"#,
    ))
    .expect("one name, two keywords");
    assert!(
        reason.contains("libs/cart/src/money.ts:1  const  total"),
        "{reason}"
    );
    let reason = refused(&bash(repo.root(), "rg -n '(class|interface) Cart' libs"))
        .expect("a group of keywords");
    assert!(
        reason.contains("libs/cart/src/cart.ts:1  class  Cart"),
        "{reason}"
    );
    assert_eq!(
        refused(&bash(
            repo.root(),
            r#"grep -rn "class Cart\|class Basket" libs"#
        )),
        None,
        "two names"
    );
}

/// SQL creates functions and types, never classes: migrations beside the
/// code that name it stop a grep for a function or a type, not one for a
/// class.
#[test]
fn sql_stops_only_a_grep_for_what_sql_defines() {
    let repo = shop();
    repo.write(
        "db/migrations/1.sql",
        "CREATE FUNCTION total() RETURNS int AS 'SELECT 1' LANGUAGE sql;\n",
    )
    .write(
        "libs/cart/src/money.ts",
        "export type Money = number;\nexport function total() {\n  return 1;\n}\n",
    )
    .commit();
    let reason =
        refused(&bash(repo.root(), "grep -rn 'class Cart' .")).expect("SQL defines no class");
    assert!(
        reason.contains("libs/cart/src/cart.ts:1  class  Cart"),
        "{reason}"
    );
    let reason = refused(&bash(repo.root(), "grep -rn 'type Money' ."))
        .expect("the migration does not name Money");
    assert!(
        reason.contains("libs/cart/src/money.ts:1  type  Money"),
        "{reason}"
    );
    for wanted in ["function total", "fn total"] {
        let out = bash(repo.root(), &format!("grep -rn '{wanted}' ."));
        assert_eq!(refused(&out), None, "{wanted}");
        let out = bash(repo.root(), &format!("grep -rn '{wanted}' libs"));
        assert!(
            refused(&out).is_some(),
            "{wanted} under libs, where no SQL is"
        );
    }
}

/// In a folder of repositories the tools name a file from the folder, so
/// the refusal does too, and the command it gives finds the file.
#[test]
fn a_long_file_in_a_folder_of_repositories_is_named_from_the_folder() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let dir = root.join("api");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/long.ts"), source(LONG_FILE_LINES + 50)).unwrap();
    support::git_in(&dir, &["init", "-q", "-b", "main"]);
    let event = |cwd: &Path| {
        json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": cwd,
            "tool_input": {"file_path": dir.join("src/long.ts")}})
        .to_string()
    };
    let reason = refused(&hook(&event(&root))).expect("refused");
    assert!(
        reason.contains("`codeglance file api/src/long.ts`"),
        "{reason}"
    );
    let file = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["file", "api/src/long.ts"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        file.status.success(),
        "{}",
        String::from_utf8_lossy(&file.stderr)
    );
    let reason = refused(&hook(&event(&dir))).expect("refused");
    assert!(
        reason.contains("`codeglance file src/long.ts`"),
        "inside the repository: {reason}"
    );
}

#[test]
fn a_grep_over_a_folder_of_repositories_is_answered_from_all_of_them() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    for repository in ["api", "web"] {
        let dir = root.join(repository);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/cart.ts"), "export class Cart {}\n").unwrap();
        support::git_in(&dir, &["init", "-q", "-b", "main"]);
        support::git_in(&dir, &["add", "-A"]);
        support::git_in(&dir, &["commit", "-q", "--no-verify", "-m", "f"]);
    }
    let reason = refused(&bash(&root, "grep -rn 'class Cart' .")).expect("refused");
    assert!(
        reason.contains("`Cart` is defined, which")
            && reason
                .contains("\napi/src/cart.ts:1  class  Cart\nweb/src/cart.ts:1  class  Cart\n"),
        "{reason}"
    );
    let reason = refused(&bash(&root, "grep -rn 'class Cart' web")).expect("one repository of it");
    assert!(
        reason.contains(&format!(
            "`Cart` is defined, which this grep looks for:\n\
             paths from {}:\nsrc/cart.ts:1  class  Cart\nRead",
            root.join("web").display()
        )),
        "{reason}"
    );
}

#[test]
fn a_grep_among_other_commands_is_answered_and_the_rest_asked_again() {
    let repo = shop();
    let reason = refused(&bash(
        repo.root(),
        "sed -n 1,3p src/lib.rs; grep -n -A4 'export class Cart' libs/cart/src/cart.ts; git status",
    ))
    .expect("refused with the answer");
    assert_eq!(
        reason,
        "codeglance knows where `Cart` is defined under libs/cart/src/cart.ts, which this grep looks for:\n\
         libs/cart/src/cart.ts:1  class  Cart\n\
         Run the command again with `codeglance read Cart` in place of this grep: it prints the source, \
         and the rest of the command runs as you wrote it. For every place it is used, grep the name alone."
    );
    let reason = refused(&bash(
        repo.root(),
        "grep -rn 'class Basket' .; grep -rn 'Cart' . | head; cd src && grep -n 'fn total' lib.rs",
    ))
    .expect("the first grep the guard can answer");
    assert!(
        reason.starts_with("codeglance knows where `total` is defined under src/lib.rs,"),
        "{reason}"
    );
}

#[test]
fn a_grep_after_a_cd_home_is_answered_from_there() {
    let repo = shop();
    let home = repo.root().parent().unwrap();
    let name = repo.root().file_name().unwrap().to_str().unwrap();
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": "/",
        "tool_input": {"command": format!("cd ~/{name} && grep -rn 'class Cart' libs | head -3")}});
    let reason = refused(&hook_at_home(&event, home)).expect("refused");
    assert!(
        reason.contains("\nlibs/cart/src/cart.ts:1  class  Cart\nRead those lines"),
        "{reason}"
    );
    repo.write("libs/long.ts", &source(LONG_FILE_LINES + 1));
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": "/",
        "tool_input": {"command": format!("cd ~/{name} && cat libs/long.ts")}});
    let reason = refused(&hook_at_home(&event, home)).expect("the read guard follows it too");
    assert!(reason.starts_with("libs/long.ts is 151 lines."), "{reason}");
}

#[test]
fn a_chain_too_long_to_send_again_runs_but_a_long_grep_alone_is_answered() {
    let repo = shop();
    let chain = |length: usize| {
        let start = "grep -rn 'class Cart' libs; echo ";
        format!("{start}{}", "x".repeat(length - start.len()))
    };
    assert_eq!(chain(RESEND_LIMIT).chars().count(), RESEND_LIMIT);
    assert!(
        refused(&bash(repo.root(), &chain(RESEND_LIMIT))).is_some(),
        "up to the limit"
    );
    assert_eq!(
        refused(&bash(repo.root(), &chain(RESEND_LIMIT + 1))),
        None,
        "past it"
    );
    let alone = format!("grep -rn 'class Cart' {}", ["libs"; 100].join(" "));
    assert!(alone.chars().count() > RESEND_LIMIT);
    assert!(
        refused(&bash(repo.root(), &alone)).is_some(),
        "nothing to send again"
    );
}

/// The UTC time now, as transcripts write it.
fn utc_now() -> String {
    let out = Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Another session beside `own`, writing now, that edited `files` just now.
fn neighbour_beside(own: &Path, files: &[&str]) {
    let now = utc_now();
    let mut events = vec![json!({"type": "custom-title", "customTitle": "Paint tool"})];
    for file in files {
        events.push(json!({"type": "assistant", "gitBranch": "feat/7", "timestamp": now,
            "message": {"content": [{"type": "tool_use", "name": "Edit", "input": {"file_path": file}}]}}));
    }
    events.push(json!({"type": "assistant", "gitBranch": "feat/7", "message": {"content": [{"type": "text", "text": "Brush added."}]}}));
    let text: Vec<String> = events.iter().map(Value::to_string).collect();
    std::fs::write(own.with_file_name("ne1ghbour.jsonl"), text.join("\n")).unwrap();
}

fn edit_done(transcript: &Path, file: &str) -> Value {
    json!({"hook_event_name": "PostToolUse", "tool_name": "Edit", "tool_input": {"file_path": file}, "tool_response": {}, "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

#[test]
fn a_new_session_hears_of_the_others_and_a_compacted_one_does_not() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    neighbour_beside(&transcript, &[]);
    for source in ["startup", "resume", "clear"] {
        let context = added_context(
            &hook_at_home(&compact_event(&transcript, source), home.path()),
            "SessionStart",
        );
        assert!(
            context.starts_with("Other sessions of this project"),
            "{context}"
        );
        assert!(
            context.contains(
                "- working now · ne1ghbou · \"Paint tool\" · feat/7 · said: \"Brush added.\""
            ),
            "{context}"
        );
    }
    let context = added_context(
        &hook_at_home(&compact_event(&transcript, "compact"), home.path()),
        "SessionStart",
    );
    assert!(context.contains("the whole session is in"), "{context}");
    assert!(!context.contains("Other sessions"), "{context}");
}

#[test]
fn an_edit_of_a_file_a_neighbour_just_edited_is_told_beside_a_put_back() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    neighbour_beside(&transcript, &["/r/a.ts", "/r/b.ts"]);
    assert_eq!(
        hook_at_home(&tool_done(&transcript), home.path()),
        "",
        "not an edit"
    );
    assert_eq!(
        hook_at_home(&edit_done(&transcript, "/r/c.ts"), home.path()),
        "",
        "another file"
    );
    let context = added_context(
        &hook_at_home(&edit_done(&transcript, "/r/a.ts"), home.path()),
        "PostToolUse",
    );
    assert!(
        context.starts_with(
            "Session ne1ghbou edited /r/a.ts 0 min ago: \"Paint tool\" · feat/7 · said: \"Brush added.\"."
        ),
        "{context}"
    );
    assert_eq!(
        hook_at_home(&edit_done(&transcript, "/r/a.ts"), home.path()),
        "",
        "told once"
    );
    hook_at_home(&post_compact(&transcript, NOW), home.path());
    let context = added_context(
        &hook_at_home(&edit_done(&transcript, "/r/b.ts"), home.path()),
        "PostToolUse",
    );
    let (put_back, told) = context.rsplit_once("\n\n").unwrap();
    assert!(put_back.contains("command: git clone"), "{context}");
    assert!(
        told.starts_with("Session ne1ghbou edited /r/b.ts"),
        "{context}"
    );
}

#[test]
fn a_long_context_nudges_on_prompt_submit_once_and_never_on_tool_use() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    let mut text = std::fs::read_to_string(&transcript).unwrap();
    text.push('\n');
    text.push_str(
        &json!({
            "type": "assistant",
            "message": {
                "content": [{"type": "text", "text": "done"}],
                "usage": {
                    "input_tokens": 2_000,
                    "cache_creation_input_tokens": 5_000,
                    "cache_read_input_tokens": 260_000
                }
            }
        })
        .to_string(),
    );
    std::fs::write(&transcript, text).unwrap();

    assert_eq!(
        hook_at_home(&tool_done(&transcript), home.path()),
        "",
        "PostToolUse never nudges"
    );
    let context = added_context(
        &hook_at_home(&prompt(&transcript), home.path()),
        "UserPromptSubmit",
    );
    assert!(
        context.contains("This conversation now holds about 267k tokens of context"),
        "{context}"
    );
    assert_eq!(
        hook_at_home(&prompt(&transcript), home.path()),
        "",
        "noted once per threshold"
    );
}

fn agy_pre_tool_use(cwd: &Path, name: &str, args: Value) -> String {
    hook(
        &json!({
            "conversationId": "c1",
            "workspacePaths": [cwd],
            "transcriptPath": "/tmp/t.jsonl",
            "hookEventName": "PreToolUse",
            "cwd": cwd,
            "toolCall": { "id": "toolu_01", "name": name, "args": args },
            "stepIdx": 1,
        })
        .to_string(),
    )
}

/// The reason, when an Antigravity hook event was denied.
fn agy_denied(out: &str) -> Option<String> {
    if out.is_empty() {
        return None;
    }
    let answer: Value = serde_json::from_str(out).unwrap();
    assert_eq!(answer["decision"], "deny");
    assert!(
        answer.get("hookSpecificOutput").is_none(),
        "agy answers with top-level decision, not hookSpecificOutput: {answer}"
    );
    Some(answer["reason"].as_str().unwrap().to_owned())
}

#[test]
fn agy_view_file_and_read_file_refuse_long_files_and_allow_small_ranges() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let file = repo.root().join("src/long.ts");
    let claude_reason = refused(&read(&file, json!({}))).unwrap();

    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file }),
        )),
        Some(claude_reason.clone()),
    );
    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "read_file",
            json!({ "Path": file }),
        )),
        Some(claude_reason.clone()),
    );
    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "TargetFile": file }),
        )),
        Some(claude_reason),
    );
    assert_eq!(
        agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": 1, "EndLine": 20 }),
        ),
        "",
        "small range prints nothing, never allow"
    );
    assert!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": 1, "EndLine": LONG_FILE_LINES + 1 }),
        ))
        .is_some(),
        "range covering most of a long file is denied"
    );
    assert_eq!(
        agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": 20, "EndLine": 10 }),
        ),
        "",
        "inverted line range prints nothing and never panics"
    );
    assert!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": 1 }),
        ))
        .is_some(),
        "StartLine near top without EndLine is denied"
    );
    assert_eq!(
        agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": LONG_FILE_LINES - 10 }),
        ),
        "",
        "StartLine near end without EndLine prints nothing"
    );
    assert_eq!(
        agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "EndLine": 20 }),
        ),
        "",
        "EndLine only covering a small prefix prints nothing"
    );
}

#[test]
fn agy_run_command_applies_read_and_grep_guards_and_prints_nothing_otherwise() {
    let repo = shop();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));

    let claude_cat = refused(&bash(repo.root(), "cat src/long.ts")).unwrap();
    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "run_command",
            json!({ "CommandLine": "cat src/long.ts" }),
        )),
        Some(claude_cat),
    );

    let grep_cmd = r#"grep -rn "export class Cart" libs apps"#;
    let claude_grep = refused(&bash(repo.root(), grep_cmd)).unwrap();
    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "run_command",
            json!({ "CommandLine": grep_cmd }),
        )),
        Some(claude_grep),
    );

    assert_eq!(
        agy_pre_tool_use(repo.root(), "run_command", json!({ "CommandLine": "ls" })),
        "",
        "non-refused command prints nothing"
    );
}

#[test]
fn agy_unknown_tool_other_event_or_malformed_tool_call_prints_nothing() {
    assert_eq!(
        agy_pre_tool_use(
            Path::new("/"),
            "write_file",
            json!({ "AbsolutePath": "/a.ts" }),
        ),
        "",
    );
    assert_eq!(
        hook(
            &json!({
                "hookEventName": "PreInvocation",
                "cwd": "/",
                "toolCall": { "name": "view_file", "args": { "AbsolutePath": "/a.ts" } },
            })
            .to_string(),
        ),
        "",
    );
    assert_eq!(
        hook(&json!({ "hookEventName": "SessionStart", "cwd": "/" }).to_string()),
        "",
    );
    for malformed in [
        json!({ "hookEventName": "PreToolUse", "cwd": "/" }),
        json!({ "hookEventName": "PreToolUse", "toolCall": "bad" }),
        json!({ "hookEventName": "PreToolUse", "toolCall": { "name": "view_file" } }),
        json!({ "hookEventName": "PreToolUse", "toolCall": { "name": "view_file", "args": {} } }),
        json!({ "hookEventName": "PreToolUse", "toolCall": { "name": "run_command", "args": {} } }),
        json!({ "hookEventName": 42 }),
    ] {
        assert_eq!(hook(&malformed.to_string()), "", "{malformed}");
    }
}

#[test]
fn claude_event_keeps_claude_answer_even_with_hook_event_name_field() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let file = repo.root().join("src/long.ts");

    let expected = refused(&read(&file, json!({}))).unwrap();
    let both = hook(
        &json!({
            "hook_event_name": "PreToolUse",
            "hookEventName": "PreToolUse",
            "tool_name": "Read",
            "cwd": "/",
            "tool_input": { "file_path": file },
        })
        .to_string(),
    );
    assert_eq!(refused(&both), Some(expected));
}

#[test]
fn when_envai_recall_hook_is_registered_after_compaction_steps_aside_and_other_notices_stay() {
    let home = tempfile::tempdir().unwrap();
    let repo = TempRepo::new();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    let mut text = std::fs::read_to_string(&transcript).unwrap();
    text.push('\n');
    text.push_str(
        &json!({
            "type": "assistant",
            "message": {
                "content": [{"type": "text", "text": "done"}],
                "usage": {
                    "input_tokens": 2_000,
                    "cache_creation_input_tokens": 5_000,
                    "cache_read_input_tokens": 260_000
                }
            }
        })
        .to_string(),
    );
    std::fs::write(&transcript, text).unwrap();
    neighbour_beside(&transcript, &["/r/a.ts"]);

    let board = Board::new(&home.path().join(BOARDS_DIR), repo.root());
    Seat::named(board, repo.root().to_path_buf(), "peer")
        .note("staging is locked", board_now())
        .unwrap();

    std::fs::write(
        home.path().join(".claude/settings.json"),
        json!({
            "hooks": {
                "PostCompact": [
                    {"hooks": [{"type": "command", "command": "envai recall --event PostCompact"}]}
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    assert_eq!(
        hook_at_home(&compact_event(&transcript, "compact"), home.path()),
        "",
        "SessionStart after compaction prints no after-compaction note"
    );
    assert_eq!(
        hook_at_home(&post_compact(&transcript, NOW), home.path()),
        "",
    );
    assert!(
        !kept_summary(home.path()).exists(),
        "PostCompact writes no summary"
    );

    let startup = json!({
        "hook_event_name": "SessionStart",
        "source": "startup",
        "session_id": "5e551on",
        "cwd": repo.root(),
        "transcript_path": transcript,
    });
    let start_context = added_context(&hook_at_home(&startup, home.path()), "SessionStart");
    assert!(
        start_context.contains("Other sessions of this project"),
        "roster still appears: {start_context}"
    );
    assert!(
        start_context.contains("staging is locked"),
        "board still appears: {start_context}"
    );

    // A summary left from before envai took over is taken once and put back nowhere.
    let summary_path = kept_summary(home.path());
    std::fs::create_dir_all(summary_path.parent().unwrap()).unwrap();
    std::fs::write(&summary_path, NOW).unwrap();

    let prompt_event = json!({
        "hook_event_name": "UserPromptSubmit",
        "prompt": "go on",
        "session_id": "5e551on",
        "cwd": repo.root(),
        "transcript_path": transcript,
    });
    let prompt_context = added_context(
        &hook_at_home(&prompt_event, home.path()),
        "UserPromptSubmit",
    );
    assert!(
        prompt_context.contains("267k tokens of context"),
        "context-size still appears: {prompt_context}"
    );
    assert!(
        !prompt_context.contains("git clone"),
        "put-back adds nothing: {prompt_context}"
    );
    assert!(
        !summary_path.exists(),
        "a stale summary is taken, not left for later"
    );

    let edit_context = added_context(
        &hook_at_home(&edit_done(&transcript, "/r/a.ts"), home.path()),
        "PostToolUse",
    );
    assert!(
        edit_context.starts_with("Session ne1ghbou edited /r/a.ts"),
        "same-file still appears: {edit_context}"
    );
    assert!(
        !edit_context.contains("git clone"),
        "put-back adds nothing on PostToolUse: {edit_context}"
    );
}

#[test]
fn without_envai_hook_or_with_malformed_settings_after_compaction_runs_with_move_sentence() {
    let move_sentence = "This help moves to envai recall in the next codeglance release: \
                         brew install rubilax84/tap/envai, then envai recall --set on.";
    let other_hooks = json!({
        "hooks": {
            "SessionStart": [
                {"hooks": [{"type": "command", "command": "codeglance hook"}]}
            ]
        }
    })
    .to_string();

    for settings in [None, Some(other_hooks.as_str()), Some("{not valid json")] {
        let home = tempfile::tempdir().unwrap();
        let transcript = compacted_session(home.path(), Some(BEFORE));
        if let Some(content) = settings {
            std::fs::write(home.path().join(".claude/settings.json"), content).unwrap();
        }
        let context = added_context(
            &hook_at_home(&compact_event(&transcript, "compact"), home.path()),
            "SessionStart",
        );
        assert!(context.contains("the whole session is in"), "{context}");
        assert!(context.ends_with(move_sentence), "{context}");

        hook_at_home(&post_compact(&transcript, NOW), home.path());
        assert!(kept_summary(home.path()).exists());
        let put_back = added_context(
            &hook_at_home(&prompt(&transcript), home.path()),
            "UserPromptSubmit",
        );
        assert!(put_back.contains("command: git clone"), "{put_back}");
        assert!(!kept_summary(home.path()).exists());
    }
}

#[test]
fn a_file_read_again_unchanged_is_refused_until_a_compaction_or_a_clear() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir(repo.path().join(".git")).unwrap();
    std::fs::write(repo.path().join("a.rs"), "fn a() {}\n").unwrap();
    let transcript = home.path().join(".claude/projects/-repo/5e551on.jsonl");
    let event = |name: &str, command: &str| {
        json!({"hook_event_name": name, "tool_name": "Bash", "cwd": repo.path(),
               "tool_input": {"command": command}, "transcript_path": transcript,
               "tool_response": {"stdout": "fn a() {}\n", "stderr": "", "interrupted": false}})
    };
    let (cat, sed) = ("cat a.rs", "sed -n 1,1p a.rs");
    assert_eq!(hook_at_home(&event("PreToolUse", cat), home.path()), "");
    hook_at_home(&event("PostToolUse", cat), home.path());
    let refused = hook_at_home(&event("PreToolUse", sed), home.path());
    assert!(refused.contains("\"deny\"") && refused.contains("Already read"));
    hook_at_home(&event("PostCompact", cat), home.path());
    // Another call than the one refused, which would run again anyway.
    assert_eq!(hook_at_home(&event("PreToolUse", cat), home.path()), "");
    hook_at_home(&event("PostToolUse", cat), home.path());
    let mut start = event("SessionStart", cat);
    start["source"] = json!("clear");
    hook_at_home(&start, home.path());
    assert_eq!(hook_at_home(&event("PreToolUse", sed), home.path()), "");
}
