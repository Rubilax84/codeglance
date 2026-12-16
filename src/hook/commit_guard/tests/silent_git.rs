//! When the guard asks git nothing, and what a git that fails makes of a
//! commit: silence.

use super::{MIN, NOW, Place};
use crate::hook::commit_guard::CommitGuard;
use serde_json::json;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A git that leaves a mark when it runs, and fails.
fn marking_git(dir: &Path) -> (OsString, PathBuf) {
    let mark = dir.join("git-ran");
    let script = dir.join("git");
    fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\nexit 1\n", mark.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    (script.into_os_string(), mark)
}

#[test]
fn no_commit_no_board_or_no_others_claims_runs_no_git_and_a_failing_git_is_silence() {
    let place = Place::new();
    let (git, mark) = marking_git(place.dir.path());
    let guard = CommitGuard::new(place.sessions.clone(), place.boards.clone(), git);
    let judge = |command: &str| guard.refusal(&place.event(command, &place.root), NOW + MIN);
    assert_eq!(judge("git commit -m x"), None, "no board");
    place.claim("claude-code 7", "b.ts");
    place
        .seat("claude-code 7")
        .claims()
        .release(&[], NOW)
        .unwrap();
    assert_eq!(
        judge("git commit -m x"),
        None,
        "a board without open claims"
    );
    assert!(!mark.exists(), "git never ran");
    place.claim("codex 9", "a.ts");
    for none in ["git log", "echo commit", "git commit-tree x", "ls"] {
        assert_eq!(judge(none), None, "{none}");
    }
    let read =
        json!({"tool_name": "Read", "tool_input": {"command": "git commit"}, "cwd": place.root});
    assert_eq!(guard.refusal(&read, NOW + MIN), None);
    assert!(
        !mark.exists(),
        "git never ran for a call that makes no commit"
    );
    assert_eq!(judge("git commit -m x"), None, "git fails: silence");
    assert!(mark.exists(), "git ran once others held claims");
    let homeless = CommitGuard::new(
        PathBuf::from("sessions"),
        place.boards.clone(),
        "git".into(),
    );
    assert_eq!(
        homeless.refusal(&place.event("git commit -am x", &place.root), NOW + MIN),
        None,
        "no way past it, no refusal"
    );
}
