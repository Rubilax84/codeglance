use super::*;
use crate::board::{Kind, ORIENTATION, alive, open_claims};
use crate::hook::board_news::{TOLD_FILE, told_mark};
use serde_json::json;
use std::fs;
use std::process::Command;

const MIN: u64 = MICROS_PER_MINUTE;
const NOW: u64 = 100_000 * MIN;
const SESSION: &str = "0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f";
const OTHER_SESSION: &str = "7e8f0b7d-3c1e-5f2a-4c8e-9d613a4b5c6d";
/// The process the tests take for the agent the hook runs for.
const AGENT: u32 = 4242;
const SEAT: &str = "claude-code 7";

struct Place {
    dir: tempfile::TempDir,
    root: PathBuf,
    boards: PathBuf,
    sessions: PathBuf,
}

impl Place {
    /// A repository on `main` with the agent's own server at the board.
    fn new() -> Place {
        let place = Place::without_server();
        place.mark(SEAT, Some(AGENT));
        place
    }

    fn without_server() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        fs::create_dir_all(root.join("src")).unwrap();
        let root = root.canonicalize().unwrap();
        let status = Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(status.success());
        fs::write(root.join("src/a.rs"), "fn a() {}\n").unwrap();
        fs::write(root.join("src/b.rs"), "fn b() {}\n").unwrap();
        Place {
            boards: dir.path().join("boards"),
            sessions: dir.path().join("sessions"),
            root,
            dir,
        }
    }

    fn board(&self) -> Board {
        Board::new(&self.boards, &self.root)
    }

    /// A running server at the board as `by`, started by `parent`.
    fn mark(&self, by: &str, parent: Option<u32>) {
        let present = self.board().dir().join("present");
        fs::create_dir_all(&present).unwrap();
        let mark = Mark {
            by: by.into(),
            pid: std::process::id(),
            since: 1,
            parent,
            session: None,
        };
        let file = present.join(by.len().to_string());
        fs::write(file, serde_json::to_string(&mark).unwrap()).unwrap();
    }

    fn claims(&self) -> EditClaim {
        EditClaim {
            sessions: self.sessions.clone(),
            boards: self.boards.clone(),
            agent: Some(AGENT),
        }
    }

    fn edit(&self, tool: &str, file: &str) -> Value {
        let input = match tool {
            "NotebookEdit" => json!({"notebook_path": file}),
            _ => json!({"file_path": file}),
        };
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": tool,
            "tool_input": input,
            "cwd": self.root,
            "transcript_path": "/p/session-1.jsonl",
            "session_id": SESSION,
        })
    }

    fn subagent_edit(&self, file: &str) -> Value {
        let mut event = self.edit("Edit", file);
        event["agent_id"] = json!("a1b2");
        event
    }

    fn before(&self, event: &Value, now: u64) -> Option<String> {
        self.claims().before_edit(event, now)
    }

    fn other_claims(&self, by: &str, items: &[&str], session: &str) {
        let files = items.iter().map(|item| item.to_string()).collect();
        let claim = Entry::claim(by, files, "totals", NOW - 12 * MIN, NOW + 60 * MIN, None)
            .unwrap()
            .with_session(Some(session));
        self.board().append(&claim, &self.root).unwrap();
    }

    fn entries(&self) -> Vec<Entry> {
        self.board().entries()
    }

    fn mine(&self) -> Vec<Entry> {
        self.entries()
            .into_iter()
            .filter(|entry| entry.by == SEAT)
            .collect()
    }

    fn session_memory(&self) -> Memory {
        Memory::of_session(&self.sessions, &self.edit("Edit", "src/a.rs")).unwrap()
    }
}

#[test]
fn a_first_edit_claims_the_file_under_the_seat_with_its_session_and_branch() {
    let place = Place::new();
    assert_eq!(place.before(&place.edit("Edit", "src/a.rs"), NOW), None);
    let [claim] = <[Entry; 1]>::try_from(place.mine()).unwrap();
    assert_eq!(claim.kind, Kind::Claim);
    assert_eq!(claim.files, ["src/a.rs"]);
    assert_eq!(claim.text, "main · on edit");
    assert_eq!(claim.at, NOW);
    assert_eq!(claim.until, Some(NOW + CLAIM_MICROS));
    assert_eq!(claim.pid, Some(std::process::id()));
    assert_eq!(claim.session.as_deref(), Some(SESSION));
}

#[test]
fn every_edit_tool_claims_by_an_absolute_path_too_and_a_read_claims_nothing() {
    let place = Place::new();
    let absolute = place.root.join("src/b.rs");
    for (tool, file) in [
        ("Write", "src/a.rs"),
        ("MultiEdit", absolute.to_str().unwrap()),
        ("NotebookEdit", "src/n.ipynb"),
        ("Read", "src/c.rs"),
    ] {
        place.before(&place.edit(tool, file), NOW);
    }
    let files: Vec<String> = place.mine().into_iter().flat_map(|e| e.files).collect();
    assert_eq!(files, ["src/a.rs", "src/b.rs", "src/n.ipynb"]);
}

#[test]
fn a_later_edit_writes_nothing_until_the_claim_runs_low_then_renews_it() {
    let place = Place::new();
    let edit = place.edit("Edit", "src/a.rs");
    place.before(&edit, NOW);
    place.before(&edit, NOW + RENEW_WHEN_LEFT - MIN);
    assert_eq!(place.mine().len(), 1, "more than half left");
    place.before(&edit, NOW + RENEW_WHEN_LEFT + MIN);
    let renewed = place.mine();
    assert_eq!(renewed.len(), 2, "renewed");
    let until = NOW + RENEW_WHEN_LEFT + MIN + CLAIM_MICROS;
    assert_eq!(renewed[1].until, Some(until));
    let open = open_claims(&place.entries(), NOW + CLAIM_MICROS + MIN, alive);
    assert_eq!(open.len(), 1, "the renewal holds past the first");
}

#[test]
fn a_claim_whose_server_ended_is_made_again_by_the_next_edit() {
    let place = Place::new();
    Kept::new(&place.session_memory()).put(Held {
        root: place.root.to_str().unwrap().into(),
        file: "src/a.rs".into(),
        until: NOW + CLAIM_MICROS,
        pid: 0,
        by: "claude-code 1".into(),
    });
    place.before(&place.edit("Edit", "src/a.rs"), NOW);
    assert_eq!(place.mine().len(), 1);
}

#[test]
fn another_sessions_claim_is_one_line_once_and_the_edit_is_claimed_all_the_same() {
    let place = Place::new();
    place.other_claims("codex 9", &["src/a.rs"], OTHER_SESSION);
    let line = place.before(&place.edit("Edit", "src/a.rs"), NOW).unwrap();
    assert!(
        line.contains("12 min ago, codex 9 · session 7e8f0b7d claimed src/a.rs: \"totals\""),
        "{line}"
    );
    assert!(line.contains("Your edit goes ahead"), "{line}");
    assert!(line.contains(ORIENTATION), "{line}");
    assert_eq!(place.mine().len(), 1, "claimed all the same");
    let renewal = NOW + RENEW_WHEN_LEFT + MIN;
    let again = place.before(&place.edit("Edit", "src/a.rs"), renewal);
    assert_eq!(again, None, "a renewal says nothing");
    let told = Memory::of(&place.sessions, &place.edit("Edit", "src/a.rs")).unwrap();
    let told = told.read(TOLD_FILE).unwrap();
    assert!(
        told.starts_with("codex 9\t"),
        "the news will not say it again"
    );
}

#[test]
fn a_claim_told_of_before_is_not_said_again_by_a_first_edit() {
    let place = Place::new();
    place.other_claims("codex 9", &["src/a.rs"], OTHER_SESSION);
    let session = place.session_memory();
    let told = place.board().entries().pop().unwrap();
    session.append(TOLD_FILE, &[told_mark(&told, "src/a.rs")]);
    assert_eq!(place.before(&place.edit("Edit", "src/a.rs"), NOW), None);
    assert_eq!(place.mine().len(), 1);
}

#[test]
fn a_folder_claim_is_said_and_a_symbol_or_another_file_is_not() {
    let place = Place::new();
    place.other_claims("codex 9", &["src/a.rs#a", "src/b.rs"], OTHER_SESSION);
    let line = place.before(&place.edit("Edit", "src/a.rs"), NOW);
    assert_eq!(line, None, "a symbol shows only once the edit is made");
    let place = Place::new();
    place.other_claims("codex 9", &["src/"], OTHER_SESSION);
    let line = place.before(&place.edit("Edit", "src/a.rs"), NOW).unwrap();
    assert!(line.contains("claimed src/"), "{line}");
}

#[test]
fn a_claim_of_the_session_or_of_the_seat_is_no_others() {
    let place = Place::new();
    place.other_claims("claude-code 7 / Explore", &["src/a.rs"], SESSION);
    place.other_claims(SEAT, &["src/b.rs"], OTHER_SESSION);
    assert_eq!(place.before(&place.edit("Edit", "src/a.rs"), NOW), None);
    assert_eq!(place.before(&place.edit("Edit", "src/b.rs"), NOW), None);
}

#[test]
fn a_subagent_claims_in_its_sessions_name_and_shares_its_claims() {
    let place = Place::new();
    place.before(&place.subagent_edit("src/a.rs"), NOW);
    let [claim] = <[Entry; 1]>::try_from(place.mine()).unwrap();
    assert_eq!(claim.by, SEAT);
    assert_eq!(claim.session.as_deref(), Some(SESSION));
    place.before(&place.edit("Edit", "src/a.rs"), NOW + MIN);
    assert_eq!(place.mine().len(), 1, "the session holds it already");
}

#[test]
fn a_file_outside_the_repository_its_git_folder_or_a_folder_is_not_claimed() {
    let place = Place::new();
    let outside = place.dir.path().join("elsewhere.rs");
    fs::write(&outside, "").unwrap();
    fs::create_dir_all(place.root.join("dir")).unwrap();
    std::os::unix::fs::symlink(place.dir.path(), place.root.join("out")).unwrap();
    for file in [
        outside.to_str().unwrap(),
        "../elsewhere.rs",
        "out/elsewhere.rs",
        ".git/config",
        "dir",
    ] {
        assert_eq!(place.before(&place.edit("Edit", file), NOW), None, "{file}");
    }
    assert_eq!(place.mine(), [], "nothing written");
}

#[test]
fn without_a_server_of_its_own_at_the_board_the_hook_stays_silent() {
    let place = Place::without_server();
    assert_eq!(place.before(&place.edit("Edit", "src/a.rs"), NOW), None);
    assert!(!place.board().dir().exists(), "no board, nothing made");
    place.mark("codex 1", Some(AGENT + 1));
    assert_eq!(place.before(&place.edit("Edit", "src/a.rs"), NOW), None);
    place.mark(SEAT, Some(AGENT));
    let unknown = EditClaim {
        agent: None,
        ..place.claims()
    };
    assert_eq!(
        unknown.before_edit(&place.edit("Edit", "src/a.rs"), NOW),
        None
    );
    assert_eq!(place.entries(), [], "nothing written");
}

#[test]
fn the_sessions_end_releases_its_claims_once() {
    let place = Place::new();
    place.before(&place.edit("Edit", "src/a.rs"), NOW);
    place.before(&place.subagent_edit("src/b.rs"), NOW);
    let end = json!({
        "hook_event_name": "SessionEnd",
        "cwd": place.root,
        "transcript_path": "/p/session-1.jsonl",
        "session_id": SESSION,
    });
    place.claims().at_end(&end, NOW + MIN);
    let release = place.mine().pop().unwrap();
    assert_eq!(release.kind, Kind::Release);
    assert_eq!(release.files, ["src/a.rs", "src/b.rs"]);
    assert_eq!(release.session.as_deref(), Some(SESSION));
    assert_eq!(open_claims(&place.entries(), NOW + 2 * MIN, alive), []);
    let written = place.entries().len();
    place.claims().at_end(&end, NOW + 2 * MIN);
    assert_eq!(place.entries().len(), written, "nothing left to release");
    place.before(&place.edit("Edit", "src/a.rs"), NOW + 3 * MIN);
    assert_eq!(place.mine().len(), 4, "a resumed session claims anew");
}

#[test]
fn claims_under_two_seats_and_in_two_repositories_are_released_where_each_was_made() {
    let place = Place::new();
    let other = Place::without_server();
    let (here, there) = (place.root.to_str().unwrap(), other.root.to_str().unwrap());
    let kept_by = [
        (here, "src/a.rs", "claude-code 1"),
        (here, "src/b.rs", SEAT),
        (there, "src/a.rs", SEAT),
        (here, "src/c.rs", "claude-code 1"),
        ("/nowhere/at/all", "src/a.rs", SEAT),
    ];
    let unwritable = Board::new(&place.boards, Path::new("/nowhere/at/all"));
    fs::create_dir_all(unwritable.dir().parent().unwrap()).unwrap();
    fs::write(unwritable.dir(), "a file where its folder would be").unwrap();
    let memory = place.session_memory();
    for (root, file, by) in kept_by {
        Kept::new(&memory).put(Held {
            root: root.into(),
            file: file.into(),
            until: NOW,
            pid: 1,
            by: by.into(),
        });
    }
    let away = json!({
        "hook_event_name": "SessionEnd",
        "cwd": "/",
        "transcript_path": "/p/session-1.jsonl",
        "session_id": SESSION,
    });
    place.claims().at_end(&away, NOW);
    let released = |place: &Place| -> Vec<(String, Vec<String>)> {
        Board::new(&place.boards, &place.root)
            .entries()
            .into_iter()
            .map(|entry| (entry.by, entry.files))
            .collect()
    };
    let named = |by: &str, files: &[&str]| -> (String, Vec<String>) {
        (by.to_owned(), files.iter().map(|f| f.to_string()).collect())
    };
    assert_eq!(
        released(&place),
        [
            named("claude-code 1", &["src/a.rs", "src/c.rs"]),
            named(SEAT, &["src/b.rs"]),
        ]
    );
    let there_board = Place {
        boards: place.boards.clone(),
        ..other
    };
    assert_eq!(released(&there_board), [named(SEAT, &["src/a.rs"])]);
    assert_eq!(
        Kept::new(&memory).all(),
        [],
        "a board it cannot write does not stop the others"
    );
}

#[test]
fn the_setting_turns_the_claims_off_only_with_an_off_word() {
    for off in ["off", "0", "FALSE", " no "] {
        assert!(!switched_on(Some(OsStr::new(off))), "{off}");
    }
    for on in ["on", "1", "yes", ""] {
        assert!(switched_on(Some(OsStr::new(on))), "{on}");
    }
    assert!(switched_on(None));
}
