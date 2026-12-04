use codeglance::embed::Embedder;
use codeglance::recall::render::SHOW_CHARS;
use codeglance::recall::vectors::{self, SessionVectors};
use codeglance::recall::{Recall, SESSIONS_DIR, Session as Transcript};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

const MARK: &str = "alpha";
const ENOUGH: Duration = Duration::from_secs(60);

/// Close to a question only when both carry `MARK`: a meaning the words
/// of the question do not share. Counts what it embeds.
struct MarkEmbedder {
    texts: AtomicUsize,
    fail: bool,
}

impl MarkEmbedder {
    fn new() -> Arc<MarkEmbedder> {
        Arc::new(MarkEmbedder {
            texts: AtomicUsize::new(0),
            fail: false,
        })
    }
    fn texts(&self) -> usize {
        self.texts.load(Ordering::SeqCst)
    }
}

fn mark_vector(text: &str) -> Vec<f32> {
    match text.contains(MARK) {
        true => vec![1.0, 0.0],
        false => vec![0.0, 1.0],
    }
}

impl Embedder for MarkEmbedder {
    fn id(&self) -> &str {
        "mark"
    }
    fn dims(&self) -> usize {
        2
    }
    fn embed_code(&self, texts: &[&str]) -> anyhow::Result<Vec<Vec<f32>>> {
        if self.fail {
            anyhow::bail!("broken");
        }
        self.texts.fetch_add(texts.len(), Ordering::SeqCst);
        Ok(texts.iter().map(|text| mark_vector(text)).collect())
    }
    fn embed_query(&self, query: &str) -> anyhow::Result<Vec<f32>> {
        Ok(match query.contains("meaning") {
            true => vec![1.0, 0.0],
            false => mark_vector(query),
        })
    }
}

/// A session under `<tmp>/.claude/projects/-repo/`, and where its vectors go.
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

    fn recall(&self, embedder: Option<Arc<dyn Embedder>>, budget: Duration) -> Recall {
        Recall::new(embedder, self.sessions(), budget)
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
    let recall = session.recall(None, ENOUGH);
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
    let recall = session.recall(None, ENOUGH);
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
    let recall = session.recall(None, ENOUGH);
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

#[test]
fn the_model_finds_a_meaning_the_words_miss_once_every_entry_is_embedded() {
    let session = Session::new(&story());
    let embedder = MarkEmbedder::new();
    let recall = session.recall(Some(embedder.clone()), ENOUGH);
    let answer = recall.search(&session.file, "meaning", 10).unwrap();
    assert_eq!(numbers(&answer), ["#4"], "{answer}");
    assert_eq!(embedder.texts(), 4);
    let words_only = session.recall(None, ENOUGH);
    assert!(
        words_only
            .search(&session.file, "meaning", 10)
            .unwrap()
            .starts_with("nothing found")
    );
}

#[test]
fn vectors_are_kept_per_session_and_only_new_entries_are_embedded() {
    let session = Session::new(&story());
    let embedder = MarkEmbedder::new();
    session
        .recall(Some(embedder.clone()), ENOUGH)
        .search(&session.file, "meaning", 10)
        .unwrap();
    session
        .recall(Some(embedder.clone()), ENOUGH)
        .search(&session.file, "meaning", 10)
        .unwrap();
    assert_eq!(embedder.texts(), 4, "nothing embedded twice");
    let mut lines = story();
    lines.push(said("one more alpha note"));
    session.write(&lines);
    let answer = session
        .recall(Some(embedder.clone()), ENOUGH)
        .search(&session.file, "meaning", 10)
        .unwrap();
    assert_eq!(embedder.texts(), 5);
    assert_eq!(numbers(&answer), ["#4", "#5"]);
    let folder = session.sessions().join("5e551on");
    assert!(folder.join("mark-2.vec").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "readable by its owner only");
    }
}

#[test]
fn while_any_entry_is_not_embedded_words_alone_rank() {
    let session = Session::new(&story());
    let embedder = MarkEmbedder::new();
    session
        .recall(Some(embedder.clone()), ENOUGH)
        .search(&session.file, "meaning", 10)
        .unwrap();
    let mut lines = story();
    lines.push(said("unembedded"));
    session.write(&lines);
    let out_of_time = session.recall(Some(embedder.clone()), Duration::ZERO);
    let answer = out_of_time.search(&session.file, "meaning", 10).unwrap();
    assert!(answer.starts_with("nothing found"), "{answer}");
    assert_eq!(embedder.texts(), 4, "no time to embed");
    let by_words = out_of_time.search(&session.file, "unembedded", 10).unwrap();
    assert_eq!(numbers(&by_words), ["#5"]);
}

#[test]
fn a_failing_model_leaves_the_words() {
    let session = Session::new(&story());
    let broken = Arc::new(MarkEmbedder {
        texts: AtomicUsize::new(0),
        fail: true,
    });
    let recall = session.recall(Some(broken), ENOUGH);
    assert_eq!(
        numbers(&recall.search(&session.file, "cargo test", 10).unwrap()),
        ["#3"]
    );
    assert!(!session.sessions().exists(), "nothing written");
}

#[test]
fn a_record_cut_short_or_of_the_wrong_length_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionVectors::new(dir.path(), "s", "space", 2);
    store.append(&[
        (vectors::key("a"), vec![1.0, 0.5]),
        (vectors::key("b"), vec![1.0]),
    ]);
    let file = dir.path().join("s/space-2.vec");
    let mut bytes = std::fs::read(&file).unwrap();
    bytes.extend_from_slice(&[7; 9]);
    std::fs::write(&file, bytes).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[&vectors::key("a")], vec![1.0, 0.5]);
    store.append(&[]);
    assert_eq!(store.load().len(), 1);
}

#[test]
fn a_name_never_leaves_the_sessions_folder() {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionVectors::new(dir.path(), "../../etc", "../space", 2);
    store.append(&[(vectors::key("a"), vec![1.0, 0.0])]);
    assert!(dir.path().join("______etc/___space-2.vec").is_file());
    SessionVectors::new(dir.path(), "", "x", 2).append(&[(vectors::key("a"), vec![1.0, 0.0])]);
    assert!(dir.path().join("_/x-2.vec").is_file());
}

fn age(path: &Path, days: u64) {
    let old = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
    std::fs::File::open(path)
        .unwrap()
        .set_modified(old)
        .unwrap();
}

#[test]
fn sessions_not_written_for_the_age_are_pruned_and_a_live_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["old", "live"] {
        SessionVectors::new(dir.path(), name, "s", 2)
            .append(&[(vectors::key(name), vec![1.0, 0.0])]);
    }
    let thirty = Duration::from_secs(30 * 24 * 60 * 60);
    age(&dir.path().join("old/s-2.vec"), 40);
    age(&dir.path().join("old"), 40);
    age(&dir.path().join("live"), 40);
    assert_eq!(vectors::prune(dir.path(), thirty), 1);
    assert!(!dir.path().join("old").exists());
    assert!(
        dir.path().join("live/s-2.vec").exists(),
        "its file was written now"
    );
    assert_eq!(vectors::prune(&dir.path().join("missing"), thirty), 0);
}

#[test]
fn the_same_text_twice_is_embedded_once() {
    let mut lines = story();
    lines.push(said("review the backend changes"));
    let session = Session::new(&lines);
    let embedder = MarkEmbedder::new();
    session
        .recall(Some(embedder.clone()), ENOUGH)
        .search(&session.file, "meaning", 10)
        .unwrap();
    assert_eq!(embedder.texts(), 4, "five entries, four texts");
}

#[test]
fn only_the_start_of_a_long_entry_is_searched() {
    let mut lines = story();
    lines.push(said(&format!("{} needle", "padding ".repeat(600))));
    let session = Session::new(&lines);
    let recall = session.recall(None, ENOUGH);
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
        .recall(None, ENOUGH)
        .search(&session.file, "rotate", 10)
        .unwrap();
    assert!(
        answer.starts_with("#1  2026-12-03 09:17  user  rotate the key\n"),
        "{answer}"
    );
}

#[test]
fn nothing_to_keep_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    SessionVectors::new(dir.path(), "empty", "s", 2).append(&[]);
    SessionVectors::new(dir.path(), "short", "s", 2).append(&[(vectors::key("a"), vec![1.0])]);
    assert!(!dir.path().join("empty").exists());
    assert!(!dir.path().join("short").exists());
}

#[test]
fn warming_embeds_what_a_later_search_would_wait_for() {
    let session = Session::new(&story());
    let embedder = MarkEmbedder::new();
    let entries = codeglance::transcript::entries(&std::fs::read_to_string(&session.file).unwrap());
    session
        .recall(Some(embedder.clone()), Duration::ZERO)
        .warm("5e551on", &entries);
    assert_eq!(embedder.texts(), 0, "no time, nothing embedded");
    session.recall(None, ENOUGH).warm("5e551on", &entries);
    assert!(!session.sessions().exists(), "no model, nothing written");
    session
        .recall(Some(embedder.clone()), ENOUGH)
        .warm("5e551on", &entries);
    assert_eq!(embedder.texts(), 4);
    let answer = session
        .recall(Some(embedder.clone()), Duration::ZERO)
        .search(&session.file, "meaning", 10)
        .unwrap();
    assert_eq!(
        numbers(&answer),
        ["#4"],
        "by meaning, with no time left to embed: {answer}"
    );
    assert_eq!(embedder.texts(), 4);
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

    fn recall(&self, embedder: Option<Arc<dyn Embedder>>, budget: Duration) -> Recall {
        Recall::new(embedder, self.dir.path().join(SESSIONS_DIR), budget)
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
    let recall = project.recall(None, ENOUGH);
    let answer = recall
        .search_project(&project.files, 10, "deploy key", 10)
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
        .search_project(&project.files, 10, "rollout restart", 10)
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
        .search_project(&project.files, 10, "deploy key", 1)
        .unwrap();
    assert_eq!(hits(&answer), ["aaaaaaaa #1"]);
}

#[test]
fn across_sessions_one_that_is_no_transcript_is_left_out_and_nothing_found_says_how_many() {
    let project = Project::new(&[("s1", story())]);
    let stray = project.dir.path().join("stray.jsonl");
    std::fs::write(&stray, said("the deploy key").to_string()).unwrap();
    let recall = project.recall(None, ENOUGH);
    let paths = [stray, project.files[0].clone()];
    let answer = recall.search_project(&paths, 10, "deploy key", 10).unwrap();
    assert!(
        answer.starts_with("nothing found in 1 sessions of the project"),
        "{answer}"
    );
    assert!(
        !answer.contains("not indexed"),
        "a file that is no transcript is not waiting: {answer}"
    );
    let answer = recall.search_project(&paths, 10, "clone", 10).unwrap();
    assert_eq!(hits(&answer), ["s1 #2"], "{answer}");
    assert!(recall.search_project(&paths, 10, " \t", 10).is_err());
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

#[test]
fn across_sessions_the_model_ranks_only_once_every_session_is_embedded() {
    let project = Project::new(&[
        ("s1", vec![said("an alpha note"), said("plain")]),
        ("s2", vec![said("more alpha"), said("other")]),
    ]);
    let embedder = MarkEmbedder::new();
    let unembedded = project.recall(Some(embedder.clone()), Duration::ZERO);
    let answer = unembedded
        .search_project(&project.files, 10, "meaning", 10)
        .unwrap();
    assert!(
        answer.starts_with("nothing found"),
        "nothing embedded: words alone: {answer}"
    );
    assert_eq!(embedder.texts(), 0);

    let first_only = project.recall(Some(embedder.clone()), ENOUGH);
    first_only.warm(
        "s1",
        &codeglance::transcript::entries(&std::fs::read_to_string(&project.files[0]).unwrap()),
    );
    let answer = unembedded
        .search_project(&project.files, 10, "meaning", 10)
        .unwrap();
    assert!(
        answer.starts_with("nothing found"),
        "s2 is not embedded yet: {answer}"
    );

    let answer = first_only
        .search_project(&project.files, 10, "meaning", 10)
        .unwrap();
    assert_eq!(hits(&answer)[..2], ["s1 #1", "s2 #1"], "{answer}");
    assert_eq!(
        embedder.texts(),
        4,
        "each entry embedded once, both sessions in one budget"
    );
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
fn an_older_session_is_searched_by_its_words_beside_the_latest_whole() {
    let project = older_project();
    let recall = project.recall(None, ENOUGH);
    let answer = recall
        .search_project(&project.files, 1, "how long do we keep transcripts", 10)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
    assert!(!answer.contains("not indexed"), "{answer}");
    let answer = recall
        .search_project(&project.files, 1, "round brush", 10)
        .unwrap();
    assert_eq!(hits(&answer), ["aaaaaaaa #2", "aaaaaaaa #1"], "{answer}");
    let answer = recall
        .search_project(&project.files, 1, "the owner never said", 10)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
    let answer = recall
        .search_project(&project.files, 1, "zebra", 10)
        .unwrap();
    assert!(
        answer.starts_with("nothing found in 3 sessions of the project"),
        "{answer}"
    );
}

#[test]
fn the_words_of_a_session_are_kept_and_read_again_only_when_it_changes() {
    let project = older_project();
    let recall = project.recall(None, ENOUGH);
    recall
        .search_project(&project.files, 1, "transcripts", 10)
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
    let hurried = project.recall(None, Duration::ZERO);
    let answer = hurried
        .search_project(&project.files, 1, "half a year", 10)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
    let mut grown = std::fs::read_to_string(&project.files[1]).unwrap();
    grown.push('\n');
    grown.push_str(&said("and the vectors for a month").to_string());
    std::fs::write(&project.files[1], grown).unwrap();
    let answer = recall
        .search_project(&project.files, 1, "vectors month", 10)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #3"], "{answer}");
    assert_ne!(std::fs::read(kept("bbbbbbbb-older")).unwrap(), before);
}

#[test]
fn with_no_time_the_latest_are_still_read_and_the_answer_says_how_many_wait() {
    let project = older_project();
    let hurried = project.recall(None, Duration::ZERO);
    let answer = hurried
        .search_project(&project.files, 1, "round brush", 10)
        .unwrap();
    assert_eq!(hits(&answer), ["aaaaaaaa #2", "aaaaaaaa #1"], "{answer}");
    assert!(
        answer.ends_with(
            "\n2 older sessions are not indexed yet: the next search reads more of them"
        ),
        "{answer}"
    );
    let answer = hurried
        .search_project(&project.files, 1, "half a year", 10)
        .unwrap();
    assert!(
        answer.starts_with("nothing found in 1 sessions"),
        "{answer}"
    );
    let answer = project
        .recall(None, ENOUGH)
        .search_project(&project.files, 1, "half a year", 10)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
}

#[test]
fn only_the_best_entries_of_the_older_sessions_join_the_ranking() {
    let mut many: Vec<Value> = (0..codeglance::recall::OLDER_CANDIDATES + 5)
        .map(|n| said(&format!("budget note {n}")))
        .collect();
    many.push(said("budget budget budget review"));
    let project = Project::new(&[
        ("aaaaaaaa-latest", vec![said("nothing here")]),
        ("bbbbbbbb-older", many),
    ]);
    let recall = project.recall(None, ENOUGH);
    let answer = recall
        .search_project(&project.files, 1, "budget review", 1000)
        .unwrap();
    let found = hits(&answer);
    assert_eq!(
        found.len(),
        codeglance::recall::OLDER_CANDIDATES,
        "{answer}"
    );
    assert_eq!(
        found[0],
        format!("bbbbbbbb #{}", codeglance::recall::OLDER_CANDIDATES + 6)
    );
}

#[test]
fn without_a_place_to_keep_words_every_search_reads_the_transcripts() {
    let project = older_project();
    let recall = Recall::new(None, PathBuf::new(), ENOUGH);
    let answer = recall
        .search_project(&project.files, 1, "half a year", 10)
        .unwrap();
    assert_eq!(hits(&answer), ["bbbbbbbb #2"], "{answer}");
}
