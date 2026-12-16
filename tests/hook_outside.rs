//! A long file read whole in a repository outside the session's reach runs
//! with a line naming the command, where the guard stays silent (#25); one
//! inside the reach is refused as before.

mod support;

use codeglance::hook::{LONG_FILE_LINES, OUTSIDE_HINT_EVERY};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use support::git_in;
use support::hook_run::{hook_at_home, source};

struct Machine {
    folder: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Machine {
    fn new() -> Machine {
        let machine = Machine {
            folder: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        };
        for name in ["mine", "other"] {
            let dir = machine.repo(name);
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::write(dir.join("src/long.ts"), source(LONG_FILE_LINES + 1)).unwrap();
            git_in(&dir, &["init", "-q", "-b", "main"]);
            git_in(&dir, &["add", "-A"]);
            git_in(&dir, &["commit", "-q", "--no-verify", "-m", "f"]);
        }
        machine
    }

    fn repo(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().unwrap().join(name)
    }

    /// What the hook prints for `command` run in `mine` by session `s1`.
    fn bash(&self, command: &str) -> Value {
        let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
            "cwd": self.repo("mine"), "transcript_path": "/t/s1.jsonl",
            "tool_input": {"command": command}});
        let out = hook_at_home(&event, self.home.path());
        match out.is_empty() {
            true => Value::Null,
            false => serde_json::from_str(&out).unwrap(),
        }
    }

    fn cat(&self, repo: &str) -> Value {
        self.bash(&format!(
            "cat {}",
            self.repo(repo).join("src/long.ts").display()
        ))
    }
}

fn context(answer: &Value) -> &str {
    let output = &answer["hookSpecificOutput"];
    assert!(
        output["permissionDecision"].is_null(),
        "a hint approves nothing: {answer}"
    );
    output["additionalContext"].as_str().unwrap_or_default()
}

#[test]
fn a_long_file_of_another_repository_runs_with_a_line_and_one_of_this_one_is_refused() {
    let machine = Machine::new();
    let hint = machine.cat("other");
    assert!(
        context(&hint).contains("codeglance file src/long.ts --repo "),
        "{hint}"
    );
    let refused = machine.cat("mine");
    assert_eq!(refused["hookSpecificOutput"]["permissionDecision"], "deny");
}

#[test]
fn the_hint_comes_again_only_after_the_calls_between() {
    let machine = Machine::new();
    assert!(!context(&machine.cat("other")).is_empty());
    for _ in 1..OUTSIDE_HINT_EVERY {
        assert_eq!(machine.cat("other"), Value::Null);
    }
    assert!(!context(&machine.cat("other")).is_empty());
}

#[test]
fn a_definition_grep_in_another_repository_runs_with_the_find_command() {
    let machine = Machine::new();
    let other: &Path = &machine.repo("other");
    let hint = machine.bash(&format!("grep -rn \"struct Cart\" {}", other.display()));
    assert!(
        context(&hint).contains("codeglance find Cart --repo "),
        "{hint}"
    );
}
