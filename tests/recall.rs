use codeglance::recall::render::SHOW_CHARS;
use codeglance::recall::{
    Recall, SESSIONS_DIR, Session as Transcript, drop_older_formats, prune, trim,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const ENOUGH: Duration = Duration::from_secs(60);

/// A session under `<tmp>/.claude/projects/-repo/`, and where its words go.
struct Session {
    dir: tempfile::TempDir,
    file: PathBuf,
}

impl Session {
    fn new(lines: &[Value]) -> Session {
        let dir = tempfile::tempdir().unwrap();
        let slug = dir.path().join(".claude/projects/-repo");
        std::fs::create_dir_all(&slug).unwrap();
        let session = Session {
            file: slug.join("5e551on.jsonl"),
            dir,
        };
        session.write(lines);
        session
    }

    fn write(&self, lines: &[Value]) {
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        std::fs::write(&self.file, text.join("\n")).unwrap();
    }

    fn sessions(&self) -> PathBuf {
        self.dir.path().join(SESSIONS_DIR)
    }

    fn recall(&self) -> Recall {
        Recall::new(self.sessions())
    }
}

fn said(text: &str) -> Value {
    json!({"type": "user", "timestamp": "2026-12-03T09:17:00Z", "message": {"content": text}})
}

fn ran(id: &str, command: &str, result: &str) -> [Value; 2] {
    [
        json!({"type": "assistant", "timestamp": "2026-12-03T09:18:00Z", "message": {"content": [
            {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}
        ]}}),
        json!({"type": "user", "timestamp": "2026-12-03T09:18:00Z", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": result}
        ]}}),
    ]
}

fn story() -> Vec<Value> {
    let mut lines = vec![said("review the backend changes")];
    lines.extend(ran(
        "t1",
        "git clone --no-hardlinks ~/src/backend /tmp/clone",
        "Cloning",
    ));
    lines.extend(ran("t2", "cargo test", "ok. 18 passed"));
    lines.push(said("the alpha release waits for the decision"));
    lines
}

fn numbers(answer: &str) -> Vec<String> {
    answer
        .lines()
        .filter(|line| line.starts_with('#'))
        .map(|line| line.split_whitespace().next().unwrap().to_owned())
        .collect()
}

#[test]
fn words_find_an_entry_by_a_name_it_contains_and_say_how_to_see_it_whole() {
    let session = Session::new(&story());
    let recall = session.recall();
    let answer = recall
        .search(&session.file, "clone no-hardlinks", 10)
        .unwrap();
    assert_eq!(numbers(&answer), ["#2"]);
    assert!(
        answer.contains("#2  2026-12-03 09:18  Bash  command: git clone --no-hardlinks"),
        "{answer}"
    );
    assert!(answer.contains("--show <number> --transcript"), "{answer}");
    let answer = recall.search(&session.file, "kubernetes helm", 10).unwrap();
    assert!(answer.starts_with("nothing found"), "{answer}");
    let ranked = recall.search(&session.file, "backend clone", 10).unwrap();
    assert_eq!(numbers(&ranked), ["#2", "#1"], "both words before one");
    let limited = recall.search(&session.file, "backend clone", 1).unwrap();
    assert_eq!(numbers(&limited), ["#2"]);
}

#[test]
fn an_empty_question_or_a_file_that_is_no_transcript_is_an_error() {
    let session = Session::new(&story());
    let recall = session.recall();
    assert!(recall.search(&session.file, "  ", 10).is_err());
    let notes = session.dir.path().join("notes.jsonl");
    std::fs::write(&notes, "{}").unwrap();
    let error = recall.search(&notes, "clone", 10).unwrap_err().to_string();
    assert!(error.contains("not a Claude Code transcript"), "{error}");
    let error = recall.show(&notes, &[1]).unwrap_err().to_string();
    assert!(error.contains("not a Claude Code transcript"), "{error}");
}

#[test]
fn show_prints_entries_whole_but_never_past_the_cap() {
    let long = "x".repeat(SHOW_CHARS + 25);
    let mut lines = story();
    lines.push(said(&long));
    let session = Session::new(&lines);
    let recall = session.recall();
    let shown = recall.show(&session.file, &[2, 1]).unwrap();
    assert_eq!(
        shown,
        "#2  2026-12-03 09:18  Bash\ncommand: git clone --no-hardlinks ~/src/backend /tmp/clone\n=> Cloning\n\n\
         #1  2026-12-03 09:17  user\nreview the backend changes"
    );
    let cut = recall.show(&session.file, &[5]).unwrap();
    assert!(
        cut.ends_with("… 25 more characters"),
        "{}",
        &cut[cut.len() - 40..]
    );
    for wrong in [0, 6] {
        let error = recall
            .show(&session.file, &[wrong])
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(&format!("no entry #{wrong}: the transcript has 5")),
            "{error}"
        );
    }
}

fn age(path: &Path, days: u64) {
    let old = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
    std::fs::File::open(path)
        .unwrap()
        .set_modified(old)
        .unwrap();
}

#[test]
fn only_the_start_of_a_long_entry_is_searched() {
    let mut lines = story();
    lines.push(said(&format!("{} needle", "padding ".repeat(600))));
    let session = Session::new(&lines);
    let recall = session.recall();
    assert!(
        recall
            .search(&session.file, "needle", 10)
            .unwrap()
            .starts_with("nothing found")
    );
    assert_eq!(
        numbers(&recall.search(&session.file, "padding", 10).unwrap()),
        ["#5"]
    );
}

#[test]
fn an_entry_is_listed_by_its_first_line_with_words() {
    let session = Session::new(&[said("\n\n  rotate the key\nsecond line")]);
    let answer = session
        .recall()
        .search(&session.file, "rotate", 10)
        .unwrap();
    assert!(
        answer.starts_with("#1  2026-12-03 09:17  user  rotate the key\n"),
        "{answer}"
    );
}

/// Sessions of one project, given newest first as a search across them
/// takes them.
struct Project {
    dir: tempfile::TempDir,
    files: Vec<PathBuf>,
}

impl Project {
    fn new(sessions: &[(&str, Vec<Value>)]) -> Project {
        let dir = tempfile::tempdir().unwrap();
        let slug = dir.path().join(".claude/projects/-repo");
        std::fs::create_dir_all(&slug).unwrap();
        let files = sessions
            .iter()
            .map(|(name, lines)| {
                let file = slug.join(format!("{name}.jsonl"));
                let text: Vec<String> = lines.iter().map(Value::to_string).collect();
                std::fs::write(&file, text.join("\n")).unwrap();
                file
            })
            .collect();
        Project { dir, files }
    }

    fn recall(&self) -> Recall {
        Recall::new(self.dir.path().join(SESSIONS_DIR))
    }
}

/// The `<session>  #<n>` pairs of an answer across sessions.
fn hits(answer: &str) -> Vec<String> {
    answer
        .lines()
        .filter(|line| {
            line.split_whitespace()
                .nth(1)
                .is_some_and(|w| w.starts_with('#'))
        })
        .map(|line| {
            line.split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[test]
fn across_sessions_each_hit_names_its_session_and_ties_go_to_the_newer() {
    let mut older = vec![said("the deploy key rotates on friday")];
    older.extend(ran("o1", "kubectl rollout restart api", "restarted"));
    older.extend(ran("o2", "kubectl rollout status api", "rolled out"));
    let project = Project::new(&[
        (
            "aaaaaaaa-newer-session",
            vec![said("the deploy key rotates on friday")],
        ),
        ("bbbbbbbb-older-session", older),
        ("cccccccc-unrelated", vec![said("lunch at noon")]),
    ]);
    let recall = project.recall();
    let answer = recall
        .search_project(&project.files, 10, "deploy key", 10, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["aaaaaaaa #1", "bbbbbbbb #1"], "{answer}");
    assert!(
        answer.contains("aaaaaaaa  #1  2026-12-03 09:17  user  the deploy key rotates on friday"),
        "{answer}"
    );
    let listed: Vec<&str> = answer
        .lines()
        .filter(|line| line.starts_with("  "))
        .collect();
    assert_eq!(
        listed,
        [
            format!(
                "  aaaaaaaa  {}",
                project.files[0].canonicalize().unwrap().display()
            ),
            format!(
                "  bbbbbbbb  {}",
                project.files[1].canonicalize().unwrap().display()
            ),
        ],
        "each session with a hit once, the one without none"
    );
    assert!(answer.contains("--show <number> --transcript"), "{answer}");

    let answer = recall
        .search_project(&project.files, 10, "rollout restart", 10, ENOUGH)
        .unwrap();
    assert_eq!(
        hits(&answer),
        ["bbbbbbbb #2", "bbbbbbbb #3"],
        "both words first"
    );
    let listed = answer.lines().filter(|line| line.starts_with("  ")).count();
    assert_eq!(
        listed, 1,
        "a session with two hits is listed once: {answer}"
    );
    let answer = recall
        .search_project(&project.files, 10, "deploy key", 1, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["aaaaaaaa #1"]);
}

#[test]
fn across_sessions_one_that_is_no_transcript_is_left_out_and_nothing_found_says_how_many() {
    let project = Project::new(&[("s1", story())]);
    let stray = project.dir.path().join("stray.jsonl");
    std::fs::write(&stray, said("the deploy key").to_string()).unwrap();
    let recall = project.recall();
    let paths = [stray, project.files[0].clone()];
    let answer = recall
        .search_project(&paths, 10, "deploy key", 10, ENOUGH)
        .unwrap();
    assert!(
        answer.starts_with("nothing found in 1 sessions of the project"),
        "{answer}"
    );
    assert!(
        !answer.contains("not indexed"),
        "a file that is no transcript is not waiting: {answer}"
    );
    let answer = recall
        .search_project(&paths, 10, "clone", 10, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["s1 #2"], "{answer}");
    assert!(
        recall
            .search_project(&paths, 10, " \t", 10, ENOUGH)
            .is_err()
    );
}

#[test]
fn a_session_read_for_a_search_across_keeps_only_what_is_searched() {
    let long = format!("{}{}", "x".repeat(5000), " tail");
    let project = Project::new(&[("s1", vec![said(&long), said("short")])]);
    let session = Transcript::read(&project.files[0]).unwrap();
    assert_eq!(session.name, "s1");
    assert_eq!(session.short_name(), "s1");
    assert_eq!(session.entries[0].text.len(), 4096);
    assert_eq!(session.entries[1].text, "short");
    assert!(Transcript::read(&project.dir.path().join("none.jsonl")).is_err());
}

/// The sessions of a project, newest first, the oldest past `recent`.
fn older_project() -> Project {
    let mut decided = vec![said("lunch")];
    decided.push(said(
        "we keep transcripts for half a year, decided with the owner",
    ));
    Project::new(&[
        (
            "aaaaaaaa-latest",
            vec![said("polish the paint brush"), said("the brush is round")],
        ),
        ("bbbbbbbb-older", decided),
        (
            "cccccccc-oldest",
            vec![said("an unrelated chat about lunch")],
        ),
    ])
}

#[test]
fn an_older_session_is_found_by_its_words_among_the_rest() {
    let project = older_project();
    let recall = project.recall();
    let answer = recall
        .search_project(
            &project.files,
            1,
            "how long do we keep transcripts",
            10,
            ENOUGH,
        )
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
    assert!(!answer.contains("not indexed"), "{answer}");
    let answer = recall
        .search_project(&project.files, 1, "round brush", 10, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["aaaaaaaa #2", "aaaaaaaa #1"], "{answer}");
    let answer = recall
        .search_project(&project.files, 1, "the owner never said", 10, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
    let answer = recall
        .search_project(&project.files, 1, "zebra", 10, ENOUGH)
        .unwrap();
    assert!(
        answer.starts_with("nothing found in 3 sessions of the project"),
        "{answer}"
    );
}

#[test]
fn the_words_of_a_session_are_kept_and_read_again_only_when_it_changes() {
    let project = older_project();
    let recall = project.recall();
    recall
        .search_project(&project.files, 1, "transcripts", 10, ENOUGH)
        .unwrap();
    let kept = |name: &str| {
        project
            .dir
            .path()
            .join(SESSIONS_DIR)
            .join(name)
            .join("terms.cgs")
    };
    for name in ["aaaaaaaa-latest", "bbbbbbbb-older", "cccccccc-oldest"] {
        assert!(kept(name).exists(), "{name}");
    }
    let before = std::fs::read(kept("bbbbbbbb-older")).unwrap();
    // With no time to read, the older sessions answer from their kept words.
    let hurried = project.recall();
    let answer = hurried
        .search_project(&project.files, 1, "half a year", 10, Duration::ZERO)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
    let mut grown = std::fs::read_to_string(&project.files[1]).unwrap();
    grown.push('\n');
    grown.push_str(&said("and the vectors for a month").to_string());
    std::fs::write(&project.files[1], grown).unwrap();
    let answer = recall
        .search_project(&project.files, 1, "vectors month", 10, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #3"], "{answer}");
    assert_ne!(std::fs::read(kept("bbbbbbbb-older")).unwrap(), before);
}

#[test]
fn with_no_time_the_latest_are_still_read_and_the_answer_says_how_many_wait() {
    let project = older_project();
    let hurried = project.recall();
    let answer = hurried
        .search_project(&project.files, 1, "round brush", 10, Duration::ZERO)
        .unwrap();
    assert_eq!(hits(&answer), ["aaaaaaaa #2", "aaaaaaaa #1"], "{answer}");
    assert!(
        answer.ends_with(
            "\n2 older sessions are not indexed yet: the next search reads more of them"
        ),
        "{answer}"
    );
    let answer = hurried
        .search_project(&project.files, 1, "half a year", 10, Duration::ZERO)
        .unwrap();
    assert!(
        answer.starts_with("nothing found in 1 sessions"),
        "{answer}"
    );
    let answer = project
        .recall()
        .search_project(&project.files, 1, "half a year", 10, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
}

#[test]
fn without_a_place_to_keep_words_every_search_reads_the_transcripts() {
    let project = older_project();
    let recall = Recall::new(PathBuf::new());
    let answer = recall
        .search_project(&project.files, 1, "half a year", 10, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
}

#[test]
fn sessions_not_written_for_the_age_are_pruned_and_a_live_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["old", "live"] {
        std::fs::create_dir_all(dir.path().join(name)).unwrap();
        std::fs::write(dir.path().join(name).join("terms.cgs"), name).unwrap();
    }
    let thirty = Duration::from_secs(30 * 24 * 60 * 60);
    age(&dir.path().join("old/terms.cgs"), 40);
    age(&dir.path().join("old"), 40);
    age(&dir.path().join("live"), 40);
    assert_eq!(prune(dir.path(), thirty), 1);
    assert!(!dir.path().join("old").exists());
    assert!(
        dir.path().join("live/terms.cgs").exists(),
        "its file was written now"
    );
    assert_eq!(prune(&dir.path().join("missing"), thirty), 0);
}

#[test]
fn the_vectors_older_versions_kept_are_dropped_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("s1");
    std::fs::create_dir_all(&session).unwrap();
    std::fs::write(session.join("coderankembed-3c4b608-768.vec"), "old").unwrap();
    std::fs::write(session.join("terms.cgs"), "words").unwrap();
    std::fs::write(session.join("summary"), "kept").unwrap();
    std::fs::write(dir.path().join("stray.vec"), "not a session's").unwrap();
    assert_eq!(drop_older_formats(dir.path()), 1);
    assert!(!session.join("coderankembed-3c4b608-768.vec").exists());
    assert!(session.join("terms.cgs").exists());
    assert!(session.join("summary").exists());
    assert!(dir.path().join("stray.vec").exists());
    assert_eq!(drop_older_formats(&dir.path().join("missing")), 0);
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(elsewhere.path().join("theirs.vec"), "not ours").unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("linked")).unwrap();
    assert_eq!(drop_older_formats(dir.path()), 0);
    assert!(
        elsewhere.path().join("theirs.vec").exists(),
        "a link is not followed"
    );
}

#[test]
fn an_older_session_that_says_it_better_outranks_the_latest() {
    let project = Project::new(&[
        (
            "aaaaaaaa-latest",
            vec![said(
                "a long chat that mentions the budget once among many other words about the brush",
            )],
        ),
        ("bbbbbbbb-older", vec![said("budget review done")]),
    ]);
    let answer = project
        .recall()
        .search_project(&project.files, 1, "budget review", 10, ENOUGH)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #1", "aaaaaaaa #1"], "{answer}");
}

#[test]
fn a_russian_word_is_found_in_another_of_its_forms() {
    let session = Session::new(&[said("храним транскрипты полгода"), said("обед в полдень")]);
    let answer = session
        .recall()
        .search(&session.file, "сколько хранить транскриптов", 10)
        .unwrap();
    assert_eq!(numbers(&answer), ["#1"], "{answer}");
}

/// Past the cap the folders written longest ago go, however young, until
/// the rest fit; under it nothing goes.
#[test]
fn the_sessions_folders_are_kept_within_their_cap_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    for (name, days) in [("oldest", 9), ("older", 5), ("newest", 1)] {
        let session = dir.path().join(name);
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(session.join("terms.cgs"), vec![b'w'; 100]).unwrap();
        age(&session.join("terms.cgs"), days);
        age(&session, days);
    }
    assert_eq!(trim(dir.path(), 300), 0, "all three fit");
    assert_eq!(trim(dir.path(), 150), 2);
    assert!(!dir.path().join("oldest").exists());
    assert!(!dir.path().join("older").exists());
    assert!(dir.path().join("newest/terms.cgs").exists());
    assert_eq!(trim(&dir.path().join("missing"), 0), 0);
}

/// A server's start tidies the sessions' folders as a compaction does: one
/// past the age goes, and so does what older versions left.
#[test]
fn a_server_start_tidies_the_sessions_folders() {
    let home = tempfile::tempdir().unwrap();
    let sessions = home.path().join(SESSIONS_DIR);
    let old = sessions.join("old");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("terms.cgs"), "words").unwrap();
    age(&old.join("terms.cgs"), 400);
    age(&old, 400);
    let live = sessions.join("live");
    std::fs::create_dir_all(&live).unwrap();
    std::fs::write(live.join("model-768.vec"), "old format").unwrap();
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("serve")
        .current_dir(home.path())
        .env("HOME", home.path())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let _ = server.wait();
    assert!(!old.exists(), "past the age");
    assert!(live.exists() && !live.join("model-768.vec").exists());
}
