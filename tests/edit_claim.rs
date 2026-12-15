//! The hook claims a file on the board before a session first edits it,
//! and releases what it claimed when the session ends: run as the agent's
//! harness runs it, the test standing for the agent.

mod support;

use codeglance::board::{BOARDS_DIR, Board, Entry, Kind};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::path::Path;
use support::TempRepo;
use support::hook_run::hook_with_env;

const SESSION: &str = "0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f";
const SETTING: &str = "CODEGLANCE_CLAIM_ON_EDIT";

struct Place {
    home: tempfile::TempDir,
    repo: TempRepo,
}

impl Place {
    /// A repository with `src/a.ts` and the test's own server at its board.
    fn new() -> Place {
        let place = Place {
            home: tempfile::tempdir().unwrap(),
            repo: TempRepo::new(),
        };
        place
            .repo
            .write("src/a.ts", "export const a = 1;\n")
            .commit();
        let present = place.board().dir().join("present");
        std::fs::create_dir_all(&present).unwrap();
        let me = std::process::id();
        let mark = format!(r#"{{"by":"claude-code 7","pid":{me},"since":0,"parent":{me}}}"#);
        std::fs::write(present.join(me.to_string()), mark).unwrap();
        place
    }

    fn board(&self) -> Board {
        Board::new(&self.home.path().join(BOARDS_DIR), self.repo.root())
    }

    fn hook(&self, event: Value, envs: &[(&str, &OsStr)]) -> String {
        hook_with_env(&event, self.home.path(), envs)
    }

    fn edit(&self, file: &str) -> Value {
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Edit",
            "tool_input": {"file_path": file, "old_string": "1", "new_string": "2"},
            "cwd": self.repo.root(),
            "transcript_path": self.home.path().join("p/session-1.jsonl"),
            "session_id": SESSION,
        })
    }

    fn kinds(&self) -> Vec<(String, Kind, Vec<String>)> {
        self.board()
            .entries()
            .into_iter()
            .map(|entry: Entry| (entry.by, entry.kind, entry.files))
            .collect()
    }
}

#[test]
fn an_edit_claims_its_file_once_and_the_end_of_the_session_releases_it() {
    let place = Place::new();
    assert_eq!(
        place.hook(place.edit("src/a.ts"), &[]),
        "",
        "the edit runs silently"
    );
    assert_eq!(place.hook(place.edit("src/a.ts"), &[]), "");
    let end = json!({
        "hook_event_name": "SessionEnd",
        "cwd": place.repo.root(),
        "transcript_path": place.home.path().join("p/session-1.jsonl"),
        "session_id": SESSION,
    });
    assert_eq!(place.hook(end, &[]), "");
    let mine = |kind| {
        (
            "claude-code 7".to_owned(),
            kind,
            vec!["src/a.ts".to_owned()],
        )
    };
    assert_eq!(place.kinds(), [mine(Kind::Claim), mine(Kind::Release)]);
}

#[test]
fn another_sessions_claim_is_a_note_and_never_a_refusal() {
    let place = Place::new();
    let now = codeglance::board::now();
    let theirs = Entry::claim(
        "codex 9",
        vec!["src/a.ts".into()],
        "totals",
        now,
        now + 60 * 60_000_000,
        None,
    )
    .unwrap();
    place.board().append(&theirs, place.repo.root()).unwrap();
    let out: Value = serde_json::from_str(&place.hook(place.edit("src/a.ts"), &[])).unwrap();
    let answer = &out["hookSpecificOutput"];
    assert_eq!(answer["hookEventName"], "PreToolUse");
    assert_eq!(
        answer["permissionDecision"],
        Value::Null,
        "the edit goes ahead"
    );
    let line = answer["additionalContext"].as_str().unwrap();
    assert!(
        line.contains("codex 9 claimed src/a.ts: \"totals\""),
        "{line}"
    );
    assert_eq!(place.kinds().len(), 2, "claimed all the same");
}

#[test]
fn the_setting_off_or_a_file_outside_the_repository_writes_nothing() {
    let place = Place::new();
    for off in ["off", "0"] {
        let out = place.hook(place.edit("src/a.ts"), &[(SETTING, OsStr::new(off))]);
        assert_eq!(out, "", "{off}");
    }
    let outside = place.home.path().join("x.ts");
    std::fs::write(&outside, "").unwrap();
    assert_eq!(place.hook(place.edit(outside.to_str().unwrap()), &[]), "");
    assert!(!Path::new(&place.board().dir().join("board.jsonl")).exists());
    assert_eq!(place.kinds(), []);
}
