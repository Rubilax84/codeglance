mod neutral_git;
mod silent_git;
mod staged_in_the_line;

use super::*;
use crate::board::Board;
use crate::board::{Seat, alive};
use crate::hook::board_memory::SELF_FILE;
use serde_json::json;
use std::fs;
use std::process::Command;

const MIN: u64 = 60_000_000;
const NOW: u64 = 100_000 * MIN;
const SESSION: &str = "0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f";
const CART: &str = "export class Cart {\n  add(x: number) {\n    return x;\n  }\n\n  total() {\n    return 1;\n  }\n}\n";

struct Place {
    dir: tempfile::TempDir,
    root: PathBuf,
    boards: PathBuf,
    sessions: PathBuf,
}

impl Place {
    /// A repository with `a.ts` committed.
    fn new() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let place = Place {
            boards: dir.path().join("boards"),
            sessions: dir.path().join("sessions"),
            dir,
            root,
        };
        place.git(&["init", "-q"]);
        place.git(&["config", "user.email", "a@example.com"]);
        place.git(&["config", "user.name", "a"]);
        place.write(CART);
        place.git(&["add", "a.ts"]);
        place.git(&["commit", "-q", "-m", "cart"]);
        place
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    fn write(&self, text: &str) {
        fs::write(self.root.join("a.ts"), text).unwrap();
    }

    /// `a.ts` with `from` replaced by `to`.
    fn change(&self, from: &str, to: &str) {
        self.write(&CART.replace(from, to));
    }

    fn board(&self) -> Board {
        Board::new(&self.boards, &self.root)
    }

    fn seat(&self, name: &str) -> Seat {
        Seat::named(self.board(), self.root.clone(), name)
    }

    fn claim(&self, name: &str, item: &str) {
        self.seat(name)
            .claims()
            .claim(&[item.to_owned()], "totals", Some(60), NOW)
            .unwrap();
    }

    fn guard(&self) -> CommitGuard {
        CommitGuard::new(self.sessions.clone(), self.boards.clone(), "git".into())
    }

    fn event(&self, command: &str, cwd: &Path) -> Value {
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": command},
            "cwd": cwd,
            "transcript_path": "/p/session-1.jsonl",
            "session_id": SESSION,
        })
    }

    fn refusal(&self, command: &str) -> Option<String> {
        self.refusal_at(command, NOW + MIN)
    }

    fn refusal_at(&self, command: &str, now: u64) -> Option<String> {
        self.guard().refusal(&self.event(command, &self.root), now)
    }
}

#[test]
fn a_staged_change_in_a_symbol_another_claimed_is_refused_once() {
    let place = Place::new();
    place.claim("codex 9", "a.ts#Cart.total");
    place.change("return 1;", "return 2;");
    place.git(&["add", "a.ts"]);
    let refused = place.refusal("git commit -m x").unwrap();
    assert_eq!(
        refused,
        format!(
            "This commit takes changes in what other agents working now claimed on the board: \
             codex 9 claimed a.ts#Cart.total: \"totals\". Commit the rest without those files, \
             or ask them on the board; run the same command again to commit anyway. {ORIENTATION}"
        )
    );
    assert_eq!(
        place.refusal("git commit -m x"),
        None,
        "the same call again runs"
    );
    assert!(
        place.refusal("git commit -m x").is_some(),
        "and the way past is used up"
    );
    place.refusal("git commit -m y").unwrap();
    assert_eq!(
        place.refusal("git commit -m x"),
        None,
        "a call refused before another keeps its way past"
    );
    assert_eq!(place.refusal("git commit -m y"), None);
}

#[test]
fn a_staged_change_in_another_symbol_or_unstaged_is_let_through() {
    let place = Place::new();
    place.claim("codex 9", "a.ts#Cart.total");
    place.change("return x;", "return x + 1;");
    place.git(&["add", "a.ts"]);
    assert_eq!(place.refusal("git commit -m x"), None, "Cart.add");
    place.git(&["reset", "-q"]);
    place.change("return 1;", "return 2;");
    assert_eq!(place.refusal("git commit -m x"), None, "nothing staged");
    assert_eq!(
        place.refusal("git commit --amend --no-edit"),
        None,
        "an amend with nothing staged"
    );
}

#[test]
fn all_tracked_changes_count_with_a_and_what_a_git_add_before_stages() {
    let place = Place::new();
    place.claim("codex 9", "a.ts#Cart.total");
    place.change("return 1;", "return 2;");
    assert!(place.refusal("git commit -am x").is_some(), "-am");
    assert!(place.refusal("git commit -a -m y").is_some(), "-a");
    assert!(
        place.refusal("git add a.ts && git commit -m z").is_some(),
        "staged by the line itself"
    );
    assert!(
        place.refusal("git commit -m w a.ts").is_some(),
        "a path named"
    );
    assert_eq!(place.refusal("git commit -m v"), None, "staged nothing");
}

#[test]
fn a_commit_elsewhere_is_judged_in_its_own_repository() {
    let place = Place::new();
    place.claim("codex 9", "a.ts");
    place.change("return x;", "return x + 1;");
    place.git(&["add", "a.ts"]);
    let elsewhere = place.dir.path();
    let judge = |command: String| {
        place
            .guard()
            .refusal(&place.event(&command, elsewhere), NOW + MIN)
    };
    assert!(
        judge(format!("git -C {} commit -m x", place.root.display())).is_some(),
        "a whole-file claim meets any change of it"
    );
    assert!(judge(format!("cd {} && git commit -m y", place.root.display())).is_some());
    assert_eq!(
        judge("git commit -m z".to_owned()),
        None,
        "no repository where it runs"
    );
}

#[test]
fn a_symbol_moved_since_its_claim_is_found_where_the_commit_has_it() {
    let place = Place::new();
    place.claim("codex 9", "a.ts#Cart.total");
    let moved = CART.replace(
        "export class Cart {\n",
        "export class Cart {\n  a() {}\n  b() {}\n  c() {}\n",
    );
    place.write(&moved);
    place.git(&["add", "a.ts"]);
    place.git(&["commit", "-q", "-m", "moved"]);
    let changed = moved.replace("return 1;", "return 2;");
    place.write(&changed);
    place.git(&["add", "a.ts"]);
    // Unstaged lines above it shift the working tree, not the index.
    place.write(&format!("// 1\n// 2\n// 3\n// 4\n// 5\n// 6\n{changed}"));
    assert!(
        place.refusal("git commit -m x").is_some(),
        "at its new lines"
    );
    place.claim("codex 9", "a.ts#Cart.gone");
    let gone = place.refusal("git commit -m y").unwrap();
    assert!(
        gone.contains("codex 9 claimed a.ts#Cart.gone (not found now)"),
        "{gone}"
    );
}

#[test]
fn ones_own_claims_and_those_that_ended_never_stop_it() {
    let place = Place::new();
    place.change("return 1;", "return 2;");
    place.git(&["add", "a.ts"]);
    place.claim("claude-code 7", "a.ts#Cart.total");
    let memory = Memory::of(&place.sessions, &place.event("", &place.root)).unwrap();
    memory.write(SELF_FILE, "claude-code 7");
    assert_eq!(place.refusal("git commit -m x"), None, "its own, by name");
    memory.forget(SELF_FILE);
    assert!(
        place.refusal("git commit -m x").is_some(),
        "another's without the name"
    );
    assert_eq!(
        place.refusal_at("git commit -m y", NOW + 61 * MIN),
        None,
        "its time ran out"
    );

    let place = Place::new();
    place.change("return 1;", "return 2;");
    place.git(&["add", "a.ts"]);
    let mut child = Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    assert!(!alive(pid));
    Seat::served(place.board(), place.root.clone(), pid)
        .claims()
        .claim(&["a.ts".to_owned()], "", Some(60), NOW)
        .unwrap();
    assert_eq!(place.refusal("git commit -m x"), None, "its process ended");
    Seat::served(place.board(), place.root.clone(), std::process::id())
        .claims()
        .claim(&["a.ts".to_owned()], "", Some(60), NOW)
        .unwrap();
    assert!(
        place.refusal("git commit -m x").is_some(),
        "a process that runs"
    );
}

#[test]
fn a_claim_of_the_same_session_is_its_own() {
    let own = Own {
        name: None,
        session: Some(SESSION.to_owned()),
    };
    let claim = Entry::claim("codex 9", vec!["a.ts".into()], "", 1, 9, None).unwrap();
    assert!(!own.holds(&claim));
    assert!(own.holds(&claim.clone().with_session(Some(SESSION))));
    assert!(!own.holds(&claim.clone().with_session(Some("other"))));
    let nobody = Own {
        name: None,
        session: None,
    };
    assert!(!nobody.holds(&claim), "no session is nobody's");
}

/// Another repository's claims and changes are not told: the refusal
/// comes before the user is asked anything.
#[test]
fn a_commit_in_a_repository_beyond_the_reach_runs() {
    let place = Place::new();
    place.claim("codex 9", "a.ts");
    place.change("return x;", "return x + 1;");
    place.git(&["add", "a.ts"]);
    let here = tempfile::tempdir().unwrap();
    crate::hook::tests::mark_repository(here.path());
    std::os::unix::fs::symlink(&place.root, here.path().join("link")).unwrap();
    let judge = |command: String, cwd: &Path| {
        place
            .guard()
            .refusal(&place.event(&command, cwd), NOW + MIN)
    };
    let root = place.root.display();
    assert_eq!(
        judge(format!("git -C {root} commit -m x"), here.path()),
        None
    );
    assert_eq!(
        judge("cd link && git commit -m y".into(), here.path()),
        None
    );
    assert_eq!(judge("git commit -m z".into(), Path::new("relative")), None);
    assert!(judge("git commit -m w".into(), &place.root).is_some());
}
