//! A refused call made again runs, and calls refused together in one
//! parallel batch each run when the batch is made again.

mod support;

use codeglance::hook::LONG_FILE_LINES;
use serde_json::{Value, json};
use std::path::Path;
use support::TempRepo;
use support::hook_run::hook_at_home;

/// What the hook prints for each of `events`, all run at once.
fn batch(events: &[Value], home: &Path) -> Vec<String> {
    std::thread::scope(|scope| {
        let runs: Vec<_> = events
            .iter()
            .map(|event| scope.spawn(move || hook_at_home(event, home)))
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    })
}

fn denied(out: &str) -> bool {
    out.contains("\"permissionDecision\":\"deny\"")
}

fn bash(cwd: &Path, transcript: &Path, name: &str, command: &str, stdout: &str) -> Value {
    json!({"hook_event_name": name, "tool_name": "Bash", "cwd": cwd,
           "tool_input": {"command": command}, "transcript_path": transcript,
           "tool_response": {"stdout": stdout, "stderr": "", "interrupted": false}})
}

#[test]
fn long_files_refused_in_one_batch_each_run_when_the_batch_is_made_again() {
    let repo = TempRepo::new();
    let long: String = (0..=LONG_FILE_LINES)
        .map(|n| format!("export const c{n} = {n};\n"))
        .collect();
    for file in ["a.ts", "b.ts", "c.ts", "d.ts"] {
        repo.write(file, &long);
    }
    repo.commit();
    let home = tempfile::tempdir().unwrap();
    let transcript = home.path().join("p/session-1.jsonl");
    // Read together, they are refused without an outline that would let
    // them through on its own.
    let reads: Vec<Value> = ["cat a.ts b.ts", "cat c.ts d.ts"]
        .iter()
        .map(|cat| bash(repo.root(), &transcript, "PreToolUse", cat, ""))
        .collect();
    assert!(batch(&reads, home.path()).iter().all(|out| denied(out)));
    assert_eq!(batch(&reads, home.path()), ["", ""], "made again, both run");
}

#[test]
fn large_diffs_refused_in_one_batch_each_run_when_the_batch_is_made_again() {
    let repo = TempRepo::new();
    let lines = |word: &str| -> String { (0..500).map(|n| format!("{word} {n}\n")).collect() };
    repo.write("big.txt", &lines("old")).commit();
    repo.write("big.txt", &lines("new")).commit();
    let home = tempfile::tempdir().unwrap();
    let transcript = home.path().join("p/session-1.jsonl");
    let diffs: Vec<Value> = ["git show HEAD", "git diff HEAD~1 HEAD"]
        .iter()
        .map(|diff| bash(repo.root(), &transcript, "PreToolUse", diff, ""))
        .collect();
    assert!(batch(&diffs, home.path()).iter().all(|out| denied(out)));
    assert_eq!(batch(&diffs, home.path()), ["", ""], "made again, both run");
}

#[test]
fn rereads_refused_in_one_batch_each_run_when_the_batch_is_made_again() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir(repo.path().join(".git")).unwrap();
    let transcript = home.path().join(".claude/projects/-repo/5e551on.jsonl");
    let mut rereads = Vec::new();
    for file in ["a.rs", "b.rs"] {
        let text = format!("fn {}() {{}}\n", &file[..1]);
        std::fs::write(repo.path().join(file), &text).unwrap();
        let cat = format!("cat {file}");
        let event = |name| bash(repo.path(), &transcript, name, &cat, &text);
        assert_eq!(hook_at_home(&event("PreToolUse"), home.path()), "");
        hook_at_home(&event("PostToolUse"), home.path());
        let sed = format!("sed -n 1,1p {file}");
        rereads.push(bash(repo.path(), &transcript, "PreToolUse", &sed, &text));
    }
    assert!(batch(&rereads, home.path()).iter().all(|out| denied(out)));
    assert_eq!(
        batch(&rereads, home.path()),
        ["", ""],
        "made again, both run"
    );
}

/// The answer lists what the outlines hold: a class inside a function is
/// not in it, so a refused grep made again runs, once, and one refused
/// without a session to keep it in says no way past.
#[test]
fn a_refused_grep_made_again_runs_once() {
    let repo = TempRepo::new();
    repo.write("src/inner1.ts", "export class Inner {}\n")
        .write("src/inner2.ts", "function make() {\n  class Inner {}\n}\n")
        .commit();
    let home = tempfile::tempdir().unwrap();
    let transcript = home.path().join("p/session-1.jsonl");
    let grep = "grep -rn 'class Inner' src";
    let event = bash(repo.root(), &transcript, "PreToolUse", grep, "");
    let first = hook_at_home(&event, home.path());
    assert!(
        denied(&first) && first.contains("make this same call again"),
        "{first}"
    );
    assert_eq!(hook_at_home(&event, home.path()), "", "made again, it runs");
    assert!(
        denied(&hook_at_home(&event, home.path())),
        "the way past is used up"
    );
    let other = bash(
        repo.root(),
        &transcript,
        "PreToolUse",
        "grep -rn 'class Inner' .",
        "",
    );
    assert!(
        denied(&hook_at_home(&other, home.path())),
        "another call is not the one refused"
    );
    let mut sessionless = event.clone();
    sessionless
        .as_object_mut()
        .unwrap()
        .remove("transcript_path");
    for _ in 0..2 {
        let out = hook_at_home(&sessionless, home.path());
        assert!(denied(&out) && !out.contains("same call again"), "{out}");
    }
}
