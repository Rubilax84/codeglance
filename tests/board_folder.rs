//! A seat that works in a folder of repositories claims and releases on
//! the board of each repository, and a claim whose holder went silent ends.

mod support;

use codeglance::board::{Board, LAPSE_AFTER, Seat};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};
use support::git_in;

const MIN: u64 = 60_000_000;

struct Folder {
    _dir: tempfile::TempDir,
    root: PathBuf,
    boards: PathBuf,
}

impl Folder {
    /// Two repositories, `one` and `two`, side by side.
    fn new() -> Folder {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for name in ["one", "two"] {
            std::fs::create_dir_all(root.join(name).join("src")).unwrap();
            git_in(&root.join(name), &["init", "-q", "-b", "main"]);
            std::fs::write(root.join(name).join("src/a.rs"), "fn a() {}\n").unwrap();
        }
        let boards = root.join("boards");
        Folder {
            _dir: dir,
            root,
            boards,
        }
    }

    /// The board of the repository (or folder) at `at`.
    fn board(&self, at: &str) -> Board {
        Board::new(&self.boards, &self.root.join(at))
    }

    /// A seat named `name` working from the folder.
    fn seat(&self, name: &str) -> Seat {
        Seat::named(self.board(""), self.root.clone(), name)
    }

    /// A seat named `name` working inside one repository alone.
    fn inside(&self, repo: &str, name: &str) -> Seat {
        let root = self.root.join(repo);
        Seat::named(self.board(repo), root, name)
    }
}

fn files_held(board: &Board) -> Vec<Vec<String>> {
    codeglance::board::open_claims(&board.entries(), 5 * MIN, |_| true)
        .into_iter()
        .map(|claim| claim.files)
        .collect()
}

#[test]
fn a_claim_goes_on_the_board_of_the_repository_each_file_is_in() {
    let folder = Folder::new();
    let seat = folder.seat("agy 1");
    let answer = seat
        .claims()
        .claim(
            &[
                "one/src/a.rs".into(),
                "two/src/a.rs#a".into(),
                "a task for all".into(),
            ],
            "both",
            None,
            MIN,
        )
        .unwrap();
    assert!(
        answer.contains("Claimed one/src/a.rs, two/src/a.rs#a, a task for all for 120 min"),
        "{answer}"
    );
    assert!(answer.contains("No other agent holds them"), "{answer}");
    assert_eq!(files_held(&folder.board("one")), [["src/a.rs"]]);
    assert_eq!(files_held(&folder.board("two")), [["src/a.rs#a"]]);
    assert_eq!(files_held(&folder.board("")), [["a task for all"]]);
    // An agent working inside `one` alone sees the claim as its own board names it.
    let neighbour = folder.inside("one", "codex 2").look(2 * MIN);
    assert!(
        neighbour.contains("src/a.rs") && neighbour.contains("agy 1"),
        "{neighbour}"
    );
}

#[test]
fn a_claim_met_on_a_repositorys_board_is_named_from_the_folder() {
    let folder = Folder::new();
    folder
        .inside("two", "codex 2")
        .claims()
        .claim(&["src/a.rs".into()], "theirs", None, MIN)
        .unwrap();
    let answer = folder
        .seat("agy 1")
        .claims()
        .claim(
            &["two/src/a.rs".into(), "one/src/a.rs".into()],
            "",
            None,
            2 * MIN,
        )
        .unwrap();
    assert!(
        answer.contains("two/src/a.rs is claimed by codex 2 too"),
        "{answer}"
    );
    assert!(!answer.contains("one/src/a.rs is claimed"), "{answer}");
}

#[test]
fn a_release_with_no_files_ends_the_seats_claims_in_every_repository_and_says_where() {
    let folder = Folder::new();
    let (mine, theirs) = (folder.seat("agy 1"), folder.inside("one", "codex 2"));
    mine.claims()
        .claim(
            &["one/src/a.rs".into(), "two/src/a.rs".into()],
            "",
            None,
            MIN,
        )
        .unwrap();
    theirs
        .claims()
        .claim(&["src/b.rs".into()], "", None, MIN)
        .unwrap();
    let answer = mine.claims().release(&[], 2 * MIN).unwrap();
    assert!(
        answer.contains("one: Released all your claims."),
        "{answer}"
    );
    assert!(
        answer.contains("two: Released all your claims."),
        "{answer}"
    );
    assert_eq!(files_held(&folder.board("two")), Vec::<Vec<String>>::new());
    assert_eq!(
        files_held(&folder.board("one")),
        [["src/b.rs"]],
        "the other agent's stays"
    );
    let again = mine.claims().release(&[], 3 * MIN).unwrap();
    assert!(
        again.ends_with("You hold no claims: nothing released."),
        "{again}"
    );
}

#[test]
fn a_release_of_named_files_goes_to_their_repositories_and_says_what_it_did_not_hold() {
    let folder = Folder::new();
    let seat = folder.seat("agy 1");
    seat.claims()
        .claim(
            &["one/src/a.rs".into(), "two/src/a.rs".into()],
            "",
            None,
            MIN,
        )
        .unwrap();
    let answer = seat
        .claims()
        .release(&["one/src/a.rs".into(), "two/src/b.rs".into()], 2 * MIN)
        .unwrap();
    assert!(answer.contains("one: Released one/src/a.rs."), "{answer}");
    assert!(
        answer.contains("two: You hold no claim of two/src/b.rs: nothing released for it."),
        "{answer}"
    );
    assert_eq!(files_held(&folder.board("one")), Vec::<Vec<String>>::new());
    assert_eq!(
        files_held(&folder.board("two")),
        [["src/a.rs"]],
        "what was not named stays"
    );
}

#[test]
fn in_one_repository_the_answers_name_no_repository() {
    let folder = Folder::new();
    let seat = folder.inside("one", "agy 1");
    let claimed = seat
        .claims()
        .claim(&["src/a.rs".into()], "", None, MIN)
        .unwrap();
    assert!(
        claimed.contains("Claimed src/a.rs for 120 min"),
        "{claimed}"
    );
    let released = seat.claims().release(&[], 2 * MIN).unwrap();
    assert!(
        released.ends_with("\nReleased all your claims."),
        "{released}"
    );
}

fn mark_called_at(board: &Board, pid: u32, micros: u64) {
    let file = board.dir().join("present").join(pid.to_string());
    let mark = std::fs::OpenOptions::new().write(true).open(file).unwrap();
    mark.set_modified(UNIX_EPOCH + Duration::from_micros(micros))
        .unwrap();
}

/// Marks the process as called at `micros`, which on a board written in
/// the same fake time is its last sign of life.
fn served(folder: &Folder, at: &str, micros: u64) -> (Seat, u32) {
    let pid = std::process::id();
    let root: &Path = &folder.root.join(at);
    let seat = Seat::served(folder.board(at), root.to_path_buf(), pid);
    seat.sit("antigravity", micros).unwrap();
    mark_called_at(&folder.board(at), pid, micros);
    (seat, pid)
}

#[test]
fn a_claim_of_a_session_silent_for_lapse_after_ends_and_a_call_keeps_it() {
    let folder = Folder::new();
    let t0 = 1_000_000 * MIN;
    let (seat, pid) = served(&folder, "one", t0);
    seat.claims()
        .claim(&["src/a.rs".into()], "", Some(480), t0 + MIN)
        .unwrap();
    let watcher = |n: u32| folder.inside("one", &format!("codex {n}"));
    let before = t0 + MIN + LAPSE_AFTER - MIN;
    assert!(watcher(2).look(before).contains("src/a.rs"), "still holds");
    let after = t0 + MIN + LAPSE_AFTER + MIN;
    let looked = watcher(3).look(after);
    assert!(!looked.contains("Claimed:"), "the claim ended: {looked}");
    assert!(looked.contains("(ended)"), "{looked}");
    let written = std::fs::read_to_string(folder.board("one").dir().join("board.jsonl")).unwrap();
    let until = t0 + MIN + 480 * MIN;
    assert!(
        written.contains(&format!("\"until\":{until}")),
        "the file keeps it: {written}"
    );
    // A call of the session, later than that, takes the lapse further.
    mark_called_at(&folder.board("one"), pid, t0 + 60 * MIN);
    let kept = watcher(4).look(after);
    assert!(
        kept.contains("Claimed:") && kept.contains("src/a.rs"),
        "{kept}"
    );
    // Its own time still ends it when that is sooner.
    seat.claims()
        .claim(&["src/b.rs".into()], "", Some(10), t0 + 62 * MIN)
        .unwrap();
    assert!(
        !watcher(5).look(t0 + 80 * MIN).contains("src/b.rs\n"),
        "ran out"
    );
}

#[test]
fn a_claim_by_no_process_is_never_cut_by_silence() {
    let folder = Folder::new();
    let t0 = 1_000_000 * MIN;
    let named = folder.inside("one", "cli");
    named
        .claims()
        .claim(&["src/a.rs".into()], "", Some(480), t0)
        .unwrap();
    let looked = folder.inside("one", "codex 2").look(t0 + LAPSE_AFTER * 2);
    assert!(
        looked.contains("Claimed:") && looked.contains("src/a.rs"),
        "{looked}"
    );
}

fn modified(board: &Board, pid: u32) -> u64 {
    let file = board.dir().join("present").join(pid.to_string());
    let since = std::fs::metadata(file).unwrap().modified().unwrap();
    since.duration_since(UNIX_EPOCH).unwrap().as_micros() as u64
}

#[test]
fn a_session_claiming_in_a_folder_is_at_each_board_and_a_call_is_noted_at_all_of_them_once_a_minute()
 {
    let folder = Folder::new();
    let t0 = 1_000_000 * MIN;
    let (seat, pid) = served(&folder, "", t0);
    seat.claims()
        .claim(
            &["one/src/a.rs".into(), "two/src/a.rs".into()],
            "",
            None,
            t0 + MIN,
        )
        .unwrap();
    for at in ["", "one", "two"] {
        let marks = folder.board(at).marks().present();
        assert_eq!(marks.len(), 1, "{at}");
        assert_eq!(
            marks[0].by,
            seat.name().split(" / ").next().unwrap(),
            "{at}"
        );
        mark_called_at(&folder.board(at), pid, t0);
    }
    let now = codeglance::board::now();
    seat.called(now);
    for at in ["", "one", "two"] {
        assert!(modified(&folder.board(at), pid) >= now, "{at}: noted");
        mark_called_at(&folder.board(at), pid, t0);
    }
    seat.called(now + MIN / 2);
    assert_eq!(
        modified(&folder.board("one"), pid),
        t0,
        "not again within a minute"
    );
    seat.called(now + MIN);
    assert!(modified(&folder.board("one"), pid) >= now, "a minute later");
    // A second claim at the same board does not mark it again.
    seat.claims()
        .claim(&["one/src/b.rs".into()], "", None, t0 + 2 * MIN)
        .unwrap();
    assert_eq!(folder.board("one").marks().present().len(), 1);
    drop(seat);
    for at in ["", "one", "two"] {
        assert!(folder.board(at).marks().present().is_empty(), "{at}: left");
    }
}

#[test]
fn a_seat_no_process_holds_notes_no_call() {
    let folder = Folder::new();
    let seat = folder.seat("cli");
    seat.called(codeglance::board::now());
    assert!(folder.board("").marks().present().is_empty());
}

/// Makes the board of `at` refuse every append: its entries' file is a folder.
fn broken(folder: &Folder, at: &str) {
    let board = folder.board(at);
    std::fs::create_dir_all(board.dir().join("board.jsonl")).unwrap();
}

#[test]
fn a_claim_over_two_boards_whose_second_fails_leaves_nothing_on_the_first() {
    let folder = Folder::new();
    broken(&folder, "two");
    let seat = folder.seat("agy 1");
    let files = ["one/src/a.rs".into(), "two/src/a.rs".into()];
    assert!(seat.claims().claim(&files, "both", None, MIN).is_err());
    assert!(files_held(&folder.board("one")).is_empty());
    assert!(!folder.seat("other").look(2 * MIN).contains("Claimed:"));
}

#[test]
fn a_claim_whose_first_board_fails_writes_nothing_on_the_second() {
    let folder = Folder::new();
    broken(&folder, "one");
    let seat = folder.seat("agy 1");
    let files = ["one/src/a.rs".into(), "two/src/a.rs".into()];
    assert!(seat.claims().claim(&files, "both", None, MIN).is_err());
    assert!(folder.board("two").entries().is_empty());
}

#[test]
fn a_claim_on_boards_that_all_write_still_holds_on_each() {
    let folder = Folder::new();
    let seat = folder.seat("agy 1");
    let files = ["one/src/a.rs".into(), "two/src/a.rs".into()];
    seat.claims().claim(&files, "both", None, MIN).unwrap();
    assert_eq!(files_held(&folder.board("one")), [vec!["src/a.rs"]]);
    assert_eq!(files_held(&folder.board("two")), [vec!["src/a.rs"]]);
}

/// Rewrites the mark of `pid` as a 0.10 server wrote it: no `touched`.
fn age_mark(board: &Board, pid: u32) {
    let file = board.dir().join("present").join(pid.to_string());
    let mut mark: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(mark["touched"], true, "a new mark says it is touched");
    mark.as_object_mut().unwrap().remove("touched");
    std::fs::write(file, mark.to_string()).unwrap();
}

#[test]
fn a_claim_of_an_old_servers_mark_does_not_lapse_while_its_process_lives() {
    let folder = Folder::new();
    let t0 = 1_000_000 * MIN;
    let (seat, pid) = served(&folder, "one", t0);
    seat.claims()
        .claim(&["src/a.rs".into()], "", Some(480), t0 + MIN)
        .unwrap();
    age_mark(&folder.board("one"), pid);
    mark_called_at(&folder.board("one"), pid, t0);
    let marks = folder.board("one").marks().present();
    assert!(!marks[0].touched, "an old mark is read as not touched");
    let after = t0 + MIN + LAPSE_AFTER + MIN;
    let looked = folder.inside("one", "codex 2").look(after);
    assert!(
        looked.contains("Claimed:") && looked.contains("src/a.rs"),
        "{looked}"
    );
    let ran_out = folder.inside("one", "codex 3").look(t0 + 482 * MIN);
    assert!(
        !ran_out.contains("Claimed:"),
        "its own time still ends it: {ran_out}"
    );
}

#[test]
fn a_look_in_a_folder_shows_the_claims_inside_each_repository_from_the_folder() {
    let folder = Folder::new();
    folder
        .seat("agy 1")
        .claims()
        .claim(
            &[
                "one/src/m.rs".into(),
                "two/src/m.rs".into(),
                "README.md".into(),
            ],
            "all",
            None,
            MIN,
        )
        .unwrap();
    let looked = folder.seat("codex 2").look(2 * MIN);
    for path in ["one/src/m.rs", "two/src/m.rs", "README.md"] {
        assert!(looked.contains(&format!("- {path} ·")), "{path}: {looked}");
    }
    let alone = folder.inside("one", "codex 3").look(2 * MIN);
    assert!(
        alone.contains("- src/m.rs ·") && !alone.contains("one/src"),
        "{alone}"
    );
    assert!(!alone.contains("README.md"), "{alone}");
}

#[test]
fn a_look_makes_no_board_for_a_repository_that_has_none() {
    let folder = Folder::new();
    folder
        .seat("agy 1")
        .claims()
        .claim(&["one/src/m.rs".into()], "", None, MIN)
        .unwrap();
    let looked = folder.seat("codex 2").look(2 * MIN);
    assert!(looked.contains("one/src/m.rs"), "{looked}");
    assert!(!folder.board("two").dir().exists(), "looking made no board");
}
