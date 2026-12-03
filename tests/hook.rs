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
    hook(&json!({"tool_name": "Read", "cwd": "/", "tool_input": input}).to_string())
}

fn bash(cwd: &Path, command: &str) -> String {
    hook(&json!({"tool_name": "Bash", "cwd": cwd, "tool_input": {"command": command}}).to_string())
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
        &json!({"tool_name": "Read", "cwd": repo.root().join("src"), "tool_input": {"file_path": "long.ts"}})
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
    let grep = json!({"tool_name": "Grep", "cwd": repo.root(), "tool_input": {"path": repo.root().join("long.ts")}});
    assert_eq!(hook(&grep.to_string()), "");
    assert_eq!(hook("not json"), "");
    assert_eq!(hook(""), "");
    assert_eq!(hook("{}"), "");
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
