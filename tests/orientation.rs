//! `SubagentStart`: the orientation experiment. A subagent drawn into the
//! orientation arm is told how to look code up and the repository's shape
//! (kept for the next start), one drawn into the none arm nothing; the arm
//! is kept in the subagent's folder; `CODEGLANCE_ORIENTATION=off` says and
//! keeps nothing.

mod support;

use codeglance::hook::ORIENTATION_MAX_LINES;
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use support::TempRepo;
use support::hook_run::{hook_at_home, hook_with_env};

/// Drawn into the orientation arm by the hash of its id.
const ORIENTED: &str = "a2";
/// Drawn into the none arm.
const LEFT_ALONE: &str = "a1";

fn start(cwd: &Path, agent: &str) -> Value {
    json!({
        "hook_event_name": "SubagentStart",
        "session_id": "s1",
        "transcript_path": "/p/s1.jsonl",
        "cwd": cwd,
        "agent_id": agent,
        "agent_type": "Explore",
    })
}

fn arm_file(home: &Path, agent: &str) -> PathBuf {
    home.join(format!(
        ".cache/codeglance/sessions/s1-agent-{agent}/orientation-arm"
    ))
}

fn context(out: &str) -> String {
    let answer: Value = serde_json::from_str(out).unwrap();
    let output = &answer["hookSpecificOutput"];
    assert_eq!(output["hookEventName"], "SubagentStart");
    output["additionalContext"].as_str().unwrap().to_owned()
}

fn shop() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("libs/cart/src/cart.ts", "export class Cart {}\n")
        .write("apps/shop/src/page.ts", "new Cart();\n")
        .commit();
    repo
}

#[test]
fn the_orientation_arm_is_told_how_to_look_up_and_the_shape_once_listed() {
    let repo = shop();
    let home = tempfile::tempdir().unwrap();
    let out = hook_at_home(&start(repo.root(), ORIENTED), home.path());
    let words = context(&out);
    assert!(
        words.starts_with("codeglance, for looking code up:\n"),
        "{words}"
    );
    assert!(words.contains("`codeglance read A B C`"), "{words}");
    assert!(words.contains("holds 2 files"), "{words}");
    assert!(
        words.contains("  apps/ 1: shop\n  libs/ 1: cart"),
        "{words}"
    );
    assert!(words.lines().count() <= ORIENTATION_MAX_LINES);
    let kept = home.path().join(".cache/codeglance/orientation");
    assert_eq!(
        std::fs::read_dir(&kept).unwrap().count(),
        1,
        "kept for the next start"
    );
    assert_eq!(
        std::fs::read_to_string(arm_file(home.path(), ORIENTED)).unwrap(),
        "orientation"
    );
    assert_eq!(
        hook_at_home(&start(repo.root(), ORIENTED), home.path()),
        out,
        "a resumed subagent keeps its arm"
    );
}

#[test]
fn the_none_arm_is_told_nothing_and_its_arm_is_kept() {
    let repo = shop();
    let home = tempfile::tempdir().unwrap();
    assert_eq!(
        hook_at_home(&start(repo.root(), LEFT_ALONE), home.path()),
        ""
    );
    assert_eq!(
        std::fs::read_to_string(arm_file(home.path(), LEFT_ALONE)).unwrap(),
        "none"
    );
    assert!(
        !home.path().join(".cache/codeglance/orientation").exists(),
        "nothing listed"
    );
}

#[test]
fn outside_a_repository_the_orientation_arm_hears_the_lookups_alone() {
    let (outside, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let words = context(&hook_at_home(&start(outside.path(), ORIENTED), home.path()));
    assert!(
        words.starts_with("codeglance, for looking code up:"),
        "{words}"
    );
    assert!(!words.contains("holds"), "{words}");
}

#[test]
fn the_setting_off_says_nothing_and_keeps_no_arm() {
    let repo = shop();
    let home = tempfile::tempdir().unwrap();
    for agent in [ORIENTED, LEFT_ALONE] {
        let out = hook_with_env(
            &start(repo.root(), agent),
            home.path(),
            &[("CODEGLANCE_ORIENTATION", OsStr::new("off"))],
        );
        assert_eq!(out, "", "{agent}");
        assert!(!arm_file(home.path(), agent).exists(), "{agent}");
    }
    let on = hook_with_env(
        &start(repo.root(), ORIENTED),
        home.path(),
        &[("CODEGLANCE_ORIENTATION", OsStr::new("on"))],
    );
    assert!(context(&on).contains("holds 2 files"));
}
