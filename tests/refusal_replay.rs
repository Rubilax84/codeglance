//! A replay of the agent behaviour measured on real transcripts: a refused
//! call is made again at once, identical, when the refusal did not give
//! what the call was after. Each scenario replays a synthetic session
//! through the hook binary and counts those round trips that saved
//! nothing; the counts are what the refusals cost.

mod support;

use codeglance::board::{BOARDS_DIR, Board, Entry};
use codeglance::hook::{IGNORED_AFTER, LONG_FILE_LINES};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use support::TempRepo;
use support::hook_run::{hook_at_home, source};

const SESSION: &str = "replay-1";

/// One synthetic session: its home, its transcript, its repository.
struct Session {
    home: tempfile::TempDir,
    repo: TempRepo,
}

/// What a replayed call cost.
#[derive(Debug, Default, PartialEq, Eq)]
struct Cost {
    refused: usize,
    /// Refusals followed by the identical call.
    made_again: usize,
}

impl Session {
    fn new() -> Self {
        let repo = TempRepo::new();
        for name in ["a", "b", "c", "d", "e", "f"] {
            repo.write(&format!("src/{name}.ts"), &source(LONG_FILE_LINES * 2));
        }
        repo.write(
            "src/cart.ts",
            "export class Cart {\n  total() {\n    return 41 + 1;\n  }\n}\n",
        )
        .commit();
        Session {
            home: tempfile::tempdir().unwrap(),
            repo,
        }
    }

    fn transcript(&self) -> PathBuf {
        self.home.path().join(".claude/projects/p/replay-1.jsonl")
    }

    fn file(&self, name: &str) -> PathBuf {
        fs::canonicalize(self.repo.root().join("src").join(name)).unwrap()
    }

    fn event(&self, tool: &str, input: Value) -> Value {
        json!({
            "hook_event_name": "PreToolUse",
            "session_id": SESSION,
            "transcript_path": self.transcript(),
            "cwd": self.repo.root(),
            "tool_name": tool,
            "tool_input": input,
        })
    }

    /// The agent's call made through the hook, made again at once when it
    /// was refused and `answered` says the refusal did not give what the
    /// call was after.
    fn call(&self, event: &Value, answered: impl Fn(&str) -> bool, cost: &mut Cost) -> String {
        let out = hook_at_home(event, self.home.path());
        let Some(reason) = deny_reason(&out) else {
            return out;
        };
        cost.refused += 1;
        if !answered(&reason) {
            cost.made_again += 1;
            let again = hook_at_home(event, self.home.path());
            assert_eq!(deny_reason(&again), None, "made again, it runs");
        }
        out
    }

    /// The session's transcript shows it edited `file`, as Claude Code
    /// writes an `Edit` call.
    fn edited(&self, file: &Path) {
        let line = json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "name": "Edit", "input": {"file_path": file, "old_string": "a", "new_string": "b"}},
        ]}});
        fs::create_dir_all(self.transcript().parent().unwrap()).unwrap();
        let mut text = fs::read_to_string(self.transcript()).unwrap_or_default();
        text.push_str(&format!("{line}\n"));
        fs::write(self.transcript(), text).unwrap();
    }

    fn claimed(&self, relative: &str) {
        let now = codeglance::board::now();
        let claim = Entry::claim(
            "claude 1",
            vec![relative.into()],
            "",
            now,
            now + 600_000_000,
            None,
        )
        .unwrap()
        .with_session(Some(SESSION));
        Board::new(&self.home.path().join(BOARDS_DIR), self.repo.root())
            .append(&claim, self.repo.root())
            .unwrap();
    }
}

fn deny_reason(out: &str) -> Option<String> {
    let answer: Value = serde_json::from_str(out).ok()?;
    let output = &answer["hookSpecificOutput"];
    (output["permissionDecision"] == "deny").then(|| {
        output["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .to_owned()
    })
}

/// A whole read wants the file: no refusal gives it.
fn never(_: &str) -> bool {
    false
}

#[test]
fn reading_a_file_the_session_edited_or_claimed_costs_no_round_trip() {
    let session = Session::new();
    let mut cost = Cost::default();
    for name in ["a.ts", "b.ts"] {
        let file = session.file(name);
        session.edited(&file);
        session.call(
            &session.event("Read", json!({"file_path": file})),
            never,
            &mut cost,
        );
    }
    session.claimed("src/c.ts");
    let claimed = session.file("c.ts");
    session.call(
        &session.event("Read", json!({"file_path": claimed})),
        never,
        &mut cost,
    );
    eprintln!("edited or claimed, 3 whole reads: {cost:?}");
    assert_eq!(cost, Cost::default());
    let other = session.file("d.ts");
    session.call(
        &session.event("Read", json!({"file_path": other})),
        never,
        &mut cost,
    );
    assert_eq!(
        cost.refused, 1,
        "a file nobody works on is still outlined first"
    );
}

#[test]
fn a_session_that_ignores_refusals_pays_for_two_and_then_reads_with_the_outline() {
    let session = Session::new();
    let mut cost = Cost::default();
    let mut notes = 0;
    for name in ["a.ts", "b.ts", "c.ts", "d.ts", "e.ts", "f.ts"] {
        let event = session.event("Read", json!({"file_path": session.file(name)}));
        let out = session.call(&event, never, &mut cost);
        if out.contains("additionalContext") {
            notes += 1;
            assert!(
                !out.contains("permissionDecision"),
                "a note approves nothing: {out}"
            );
        }
    }
    eprintln!("6 whole reads, each made again when refused: {cost:?}, {notes} with the outline");
    assert_eq!(
        cost,
        Cost {
            refused: IGNORED_AFTER,
            made_again: IGNORED_AFTER
        }
    );
    assert_eq!(notes, 6 - IGNORED_AFTER);
}

#[test]
fn a_grep_for_the_lines_around_a_definition_is_answered_with_its_body() {
    let session = Session::new();
    let mut cost = Cost::default();
    // The agent wanted the body: a refusal without it is a read to follow.
    let has_body = |reason: &str| {
        let alone = "That is what the grep was after. For every place it is used, grep the name \
                     alone.";
        assert!(
            reason.contains(alone) && !reason.contains("Run the rest"),
            "{reason}"
        );
        reason.contains("return 41 + 1;")
    };
    for command in [
        "grep -n -A 8 'class Cart' src",
        "rg -C 3 'class Cart' src/cart.ts | head -20",
        "cd src && grep -B 2 -A 6 'class Cart' cart.ts",
    ] {
        session.call(
            &session.event("Bash", json!({"command": command})),
            has_body,
            &mut cost,
        );
    }
    eprintln!("3 greps for a body: {cost:?}");
    assert_eq!(
        cost,
        Cost {
            refused: 3,
            made_again: 0
        }
    );
    let mut located = Cost::default();
    session.call(
        &session.event("Bash", json!({"command": "grep -rn 'class Cart' src"})),
        |reason| reason.contains("src/cart.ts:1"),
        &mut located,
    );
    assert_eq!(
        located,
        Cost {
            refused: 1,
            made_again: 0
        },
        "a grep for the place gets the place"
    );
}

#[test]
fn a_note_never_hides_another_guard_s_refusal() {
    let session = Session::new();
    let mut cost = Cost::default();
    for name in ["a.ts", "b.ts"] {
        let event = session.event("Read", json!({"file_path": session.file(name)}));
        session.call(&event, never, &mut cost);
    }
    assert_eq!(
        cost.made_again, IGNORED_AFTER,
        "the session ignores refusals"
    );
    let file = session.file("c.ts");
    let cat = json!({"command": format!("cat {}", file.display())});
    let mut shown = session.event("Bash", cat.clone());
    shown["hook_event_name"] = json!("PostToolUse");
    shown["tool_response"] = json!({"stdout": source(LONG_FILE_LINES * 2), "stderr": ""});
    hook_at_home(&shown, session.home.path());
    let out = hook_at_home(&session.event("Bash", cat), session.home.path());
    let reason = deny_reason(&out).expect("the reread guard still refuses");
    assert!(reason.starts_with("Already read"), "{reason}");
}
