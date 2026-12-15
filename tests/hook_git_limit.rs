//! A hook holds up the agent's own call, so the git commands of its scans
//! stop at the short hook limit, not the half minute a command or tool call
//! may wait: a FIFO where `.gitignore` is makes `git status` wait forever.

#![cfg(unix)]

mod support;

use codeglance::repo::{CALL_LIMIT, HOOK_LIMIT};
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};
use support::TempRepo;
use support::hook_run::hook_at_home;

/// Well under the call limit and over the hook limit with room for the
/// rest of the hook: a hook that waited the call limit is past it.
const BOUND: Duration = Duration::from_secs(20);

fn fifo(path: &Path) {
    let made = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .unwrap();
    assert!(made.success());
}

/// A repository whose `git status` never ends.
fn hanging_repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("a.ts", "export class Cart {}\n").commit();
    fifo(&repo.root().join(".gitignore"));
    repo
}

fn timed(event: serde_json::Value) -> (String, Duration) {
    let home = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let out = hook_at_home(&event, home.path());
    (out, started.elapsed())
}

fn subagent_start(cwd: &Path) -> serde_json::Value {
    json!({
        "hook_event_name": "SubagentStart",
        "session_id": "s1",
        "transcript_path": "/p/s1.jsonl",
        "cwd": cwd,
        // Drawn into the orientation arm, the one that lists the repository.
        "agent_id": "a2",
        "agent_type": "Explore",
    })
}

#[test]
fn the_hook_limit_is_the_shorter_one() {
    assert!(HOOK_LIMIT < CALL_LIMIT);
    assert!(HOOK_LIMIT * 4 < BOUND && BOUND < CALL_LIMIT);
}

#[test]
fn a_subagent_start_in_a_hanging_repository_gives_up_at_the_hook_limit() {
    let repo = hanging_repo();
    let (out, took) = timed(subagent_start(repo.root()));
    assert!(took < BOUND, "took {took:?}");
    assert!(
        !out.is_empty() && !out.contains("holds"),
        "nothing listed when git did not answer: {out}"
    );
}

#[test]
fn a_subagent_start_in_a_folder_of_repositories_gives_up_at_the_hook_limit() {
    let folder = tempfile::tempdir().unwrap();
    let inner = folder.path().join("api");
    std::fs::create_dir(&inner).unwrap();
    support::git_in(&inner, &["init", "-q", "-b", "main"]);
    std::fs::write(inner.join("a.ts"), "export class Cart {}\n").unwrap();
    support::git_in(&inner, &["add", "-A"]);
    support::git_in(&inner, &["commit", "-q", "--no-verify", "-m", "fixture"]);
    fifo(&inner.join(".gitignore"));
    let (_, took) = timed(subagent_start(folder.path()));
    assert!(took < BOUND, "took {took:?}");
}

#[test]
fn a_grep_in_a_hanging_repository_runs_after_the_hook_limit() {
    let repo = hanging_repo();
    let (out, took) = timed(json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "cwd": repo.root(),
        "tool_input": {"command": "grep -rn 'class Cart' ."},
    }));
    assert!(took < BOUND, "took {took:?}");
    assert_eq!(out, "", "the grep runs as asked");
}
