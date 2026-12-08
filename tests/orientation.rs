//! `SubagentStart`: the hook gives a subagent the repository's shape, kept
//! for the next start, and nothing outside a repository.

mod support;

use codeglance::hook::ORIENTATION_MAX_LINES;
use serde_json::{Value, json};
use support::TempRepo;
use support::hook_run::hook_at_home;

fn start(cwd: &std::path::Path) -> Value {
    json!({
        "hook_event_name": "SubagentStart",
        "session_id": "s1",
        "transcript_path": "/p/s1.jsonl",
        "cwd": cwd,
        "agent_id": "a1",
        "agent_type": "Explore",
    })
}

#[test]
fn a_subagent_starting_in_a_repository_is_told_its_shape_once_listed() {
    let repo = TempRepo::new();
    repo.write("libs/cart/src/cart.ts", "export class Cart {}\n")
        .write("apps/shop/src/page.ts", "new Cart();\n")
        .commit();
    let home = tempfile::tempdir().unwrap();
    let out = hook_at_home(&start(repo.root()), home.path());
    let answer: Value = serde_json::from_str(&out).unwrap();
    let output = &answer["hookSpecificOutput"];
    assert_eq!(output["hookEventName"], "SubagentStart");
    let words = output["additionalContext"].as_str().unwrap();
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
    assert_eq!(hook_at_home(&start(repo.root()), home.path()), out);
}

#[test]
fn outside_a_repository_a_subagent_starts_with_nothing_added() {
    let (outside, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    assert_eq!(hook_at_home(&start(outside.path()), home.path()), "");
}
