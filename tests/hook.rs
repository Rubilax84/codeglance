mod support;

use codeglance::hook::LONG_FILE_LINES;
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
}

#[test]
fn a_file_up_to_the_limit_or_a_ranged_read_runs() {
    let repo = TempRepo::new();
    repo.write("short.ts", &source(LONG_FILE_LINES))
        .write("long.ts", &source(LONG_FILE_LINES + 50));
    let long = repo.root().join("long.ts");
    assert_eq!(
        refused(&read(&repo.root().join("short.ts"), json!({}))),
        None
    );
    assert_eq!(refused(&read(&long, json!({"offset": 1}))), None);
    assert_eq!(
        refused(&read(&long, json!({"offset": 120, "limit": 40}))),
        None
    );
    assert_eq!(
        refused(&read(&long, json!({"limit": 199}))),
        None,
        "stops short"
    );
    assert!(
        refused(&read(&long, json!({"limit": 200}))).is_some(),
        "a limit past the end is the whole file"
    );
}

#[test]
fn only_files_codeglance_outlines_are_refused() {
    let repo = TempRepo::new();
    let long = source(LONG_FILE_LINES * 2);
    repo.write("a.py", &long)
        .write("a.md", &long)
        .write("a.mjs", &long)
        .write("a.tsx", &long);
    assert_eq!(refused(&read(&repo.root().join("a.py"), json!({}))), None);
    assert_eq!(refused(&read(&repo.root().join("a.md"), json!({}))), None);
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
    assert!(refused(&bash(repo.root(), "cat src/long.ts")).is_some());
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
    assert_eq!(
        refused(&bash(
            repo.root(),
            "cat REVIEW.md src/short.ts; sed -n 1,40p src/long.ts"
        )),
        None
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

fn added_context(out: &str) -> String {
    let answer: Value = serde_json::from_str(out).unwrap();
    assert_eq!(
        answer["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );
    answer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn after_a_compaction_the_entries_the_work_in_flight_needs_come_back() {
    let home = tempfile::tempdir().unwrap();
    let summary = "1. Primary Request:\n   the weather\n2. Current Work:\n   cloning the backend for review\n3. Next Step:\n   run the review in /tmp/review-clone";
    let transcript = compacted_session(home.path(), Some(summary));
    let context = added_context(&hook_at_home(
        &compact_event(&transcript, "compact"),
        home.path(),
    ));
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
        "the first section is not asked about: {context}"
    );
}

#[test]
fn without_a_summary_only_the_way_to_search_comes_back() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), None);
    let context = added_context(&hook_at_home(
        &compact_event(&transcript, "compact"),
        home.path(),
    ));
    assert!(context.contains("codeglance recall"));
    assert!(
        !context.contains("closest to the work in flight"),
        "{context}"
    );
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
    let mut lines: Vec<Value> = (0..40)
        .map(|n| json!({"type": "user", "timestamp": "2026-12-03T09:00:00Z", "message": {"content": format!("deploy step {n} {}", "detail ".repeat(200))}}))
        .collect();
    lines.push(json!({"type": "user", "isCompactSummary": true, "message": {"content": "1. Work:\n deploy step detail\n2. Next:\n deploy detail"}}));
    let transcript = slug.join("big.jsonl");
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    std::fs::write(&transcript, text.join("\n")).unwrap();
    let context = added_context(&hook_at_home(
        &compact_event(&transcript, "compact"),
        home.path(),
    ));
    let pointer = context.find("The entries closest").unwrap();
    let entries = context[pointer..].chars().count();
    assert!(entries <= 4100, "{entries} characters of entries");
    assert!(
        context.matches("more characters").count() >= 1,
        "long entries are cut"
    );
}

#[test]
fn the_hook_after_a_compaction_prunes_old_sessions() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join(".cache/codeglance/sessions/old");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("s-2.vec"), [0u8; 4]).unwrap();
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 24 * 60 * 60);
    for path in [old.join("s-2.vec"), old.clone()] {
        std::fs::File::open(path)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
    }
    let transcript = compacted_session(home.path(), None);
    hook_at_home(&compact_event(&transcript, "compact"), home.path());
    assert!(!old.exists());
}

fn post_compact(transcript: &Path, summary: &str) -> Value {
    json!({"hook_event_name": "PostCompact", "trigger": "manual", "compact_summary": summary, "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

fn kept_summary(home: &Path) -> std::path::PathBuf {
    home.join(".cache/codeglance/sessions/5e551on/summary.txt")
}

/// What Claude Code does: PostCompact with the new summary, then
/// SessionStart, both while the transcript still ends with the summary of
/// the compaction before.
#[test]
fn the_summary_kept_after_a_compaction_is_asked_about_not_the_one_before() {
    let home = tempfile::tempdir().unwrap();
    let before = "1. Earlier:\n x\n2. Current Work:\n the weather\n3. Next Step:\n the weather";
    let transcript = compacted_session(home.path(), Some(before));
    let now = "2. Current Work:\n cloning the backend for review\n3. Next Step:\n run the review in /tmp/review-clone";
    assert_eq!(
        hook_at_home(&post_compact(&transcript, now), home.path()),
        "",
        "PostCompact answers nothing"
    );
    assert_eq!(
        std::fs::read_to_string(kept_summary(home.path())).unwrap(),
        now
    );
    let context = added_context(&hook_at_home(
        &compact_event(&transcript, "compact"),
        home.path(),
    ));
    assert!(
        context.contains("command: git clone --no-hardlinks"),
        "{context}"
    );
    assert!(!context.contains("the weather"), "{context}");
    assert!(!kept_summary(home.path()).exists(), "taken");
    let again = added_context(&hook_at_home(
        &compact_event(&transcript, "compact"),
        home.path(),
    ));
    assert!(
        again.contains("Unrelated: the weather"),
        "once taken, the transcript's own summary: {again}"
    );
}

#[test]
fn an_empty_summary_leaves_none_kept() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some("2. Current Work:\n the weather"));
    hook_at_home(
        &post_compact(&transcript, "2. Current Work:\n git clone"),
        home.path(),
    );
    hook_at_home(&post_compact(&transcript, ""), home.path());
    assert!(!kept_summary(home.path()).exists());
    let context = added_context(&hook_at_home(
        &compact_event(&transcript, "compact"),
        home.path(),
    ));
    assert!(context.contains("Unrelated: the weather"), "{context}");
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
