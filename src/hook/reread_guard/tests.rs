use super::judge::NARROW_LINES;
use super::store::RECORDS_CAP;
use super::*;
use serde_json::json;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// A repository with files and a sessions folder, for one session.
pub(super) struct Session {
    repo: tempfile::TempDir,
    sessions: tempfile::TempDir,
}

impl Session {
    pub(super) fn new() -> Session {
        let repo = tempfile::tempdir().unwrap();
        fs::create_dir(repo.path().join(".git")).unwrap();
        Session {
            repo,
            sessions: tempfile::tempdir().unwrap(),
        }
    }

    pub(super) fn guard(&self) -> RereadGuard {
        RereadGuard::new(self.sessions.path().to_path_buf())
    }

    /// `name` in the repository, of `lines` lines.
    pub(super) fn file(&self, name: &str, lines: usize) -> String {
        let path = self.repo.path().join(name);
        fs::write(&path, "line\n".repeat(lines)).unwrap();
        path.to_str().unwrap().to_owned()
    }

    pub(super) fn event(&self, name: &str, tool: &str, input: Value, agent: Option<&str>) -> Value {
        let mut event = json!({
            "hook_event_name": name,
            "tool_name": tool,
            "tool_input": input,
            "cwd": self.repo.path(),
            "transcript_path": "/home/me/.claude/projects/-r/5e551on.jsonl",
        });
        if let Some(agent) = agent {
            event["agent_id"] = json!(agent);
        }
        event
    }

    pub(super) fn pre(&self, tool: &str, input: Value) -> Option<String> {
        self.pre_in(tool, input, None)
    }

    pub(super) fn pre_in(&self, tool: &str, input: Value, agent: Option<&str>) -> Option<String> {
        self.guard()
            .refusal(&self.event("PreToolUse", tool, input, agent))
    }

    pub(super) fn post(&self, tool: &str, input: Value, response: Value) {
        self.post_in(tool, input, response, None);
    }

    pub(super) fn post_in(&self, tool: &str, input: Value, response: Value, agent: Option<&str>) {
        let mut event = self.event("PostToolUse", tool, input, agent);
        event["tool_response"] = response;
        self.guard().record(&event);
    }

    /// A Bash call's answer, shown whole.
    pub(super) fn bash(&self, command: &str) {
        self.post("Bash", json!({"command": command}), shown_whole());
    }

    /// A Read call of `file` that returned lines `first` to `last` of `total`.
    pub(super) fn read(&self, file: &str, input: Value, (first, last, total): (u64, u64, u64)) {
        let mut input = input;
        input["file_path"] = json!(file);
        self.post("Read", input, read_answer(file, first, last, total));
    }
}

pub(super) fn shown_whole() -> Value {
    json!({"stdout": "line\n", "stderr": "", "interrupted": false, "isImage": false})
}

pub(super) fn read_answer(file: &str, first: u64, last: u64, total: u64) -> Value {
    json!({"type": "text", "file": {"filePath": file, "content": "line",
        "startLine": first, "numLines": last + 1 - first, "totalLines": total}})
}

pub(super) fn read_of(file: &str, offset: u64, limit: u64) -> Value {
    json!({"file_path": file, "offset": offset, "limit": limit})
}

pub(super) fn whole(file: &str) -> Value {
    json!({"file_path": file})
}

#[test]
fn a_file_not_read_before_runs() {
    let session = Session::new();
    let file = session.file("a.rs", 10);
    assert!(session.pre("Read", whole(&file)).is_none());
    assert!(
        session
            .pre("Bash", json!({"command": "cat a.rs"}))
            .is_none()
    );
}

#[test]
fn a_whole_file_read_again_unchanged_is_refused_and_named() {
    let session = Session::new();
    let file = session.file("a.rs", 100);
    session.read(&file, json!({}), (1, 100, 100));
    let refusal = session.pre("Bash", json!({"command": "cat a.rs"})).unwrap();
    assert!(refusal.contains("a.rs the whole file, in the earlier read of the whole file"));
    assert!(refusal.contains("make this same call again and it runs"));
    assert!(session.pre("Read", read_of(&file, 5, 30)).is_some());
    assert!(
        session
            .pre("Read", json!({"file_path": file, "offset": 4}))
            .is_some(),
        "to the end, inside the whole file"
    );
}

#[test]
fn only_a_range_wholly_inside_one_earlier_read_is_refused() {
    let session = Session::new();
    let file = session.file("a.rs", 100);
    session.bash("sed -n 10,50p a.rs");
    let inside = session.pre("Read", read_of(&file, 20, 25)).unwrap();
    assert!(inside.contains("a.rs lines 20-44, in the earlier read of lines 10-50"));
    assert!(
        session.pre("Read", read_of(&file, 10, 41)).is_some(),
        "edges"
    );
    let refused = |offset, limit| session.pre("Read", read_of(&file, offset, limit)).is_some();
    assert!(refused(30, 21), "ends at 50, the last line read");
    assert!(!refused(30, 22), "ends at 51, one past it");
    assert!(refused(10, 21), "starts at 10, the first line read");
    assert!(!refused(9, 21), "starts at 9, one before it");
    assert!(
        session.pre("Read", read_of(&file, 60, 10)).is_none(),
        "outside"
    );
    assert!(
        session.pre("Read", read_of(&file, 40, 20)).is_none(),
        "partly after"
    );
    assert!(
        session.pre("Read", read_of(&file, 5, 10)).is_none(),
        "partly before"
    );
    assert!(
        session.pre("Read", whole(&file)).is_none(),
        "the whole of it"
    );
    assert!(
        session
            .pre("Read", json!({"file_path": file, "offset": 20}))
            .is_none(),
        "to the end, past the range"
    );
}

#[test]
fn a_file_whose_size_or_modification_time_changed_runs() {
    let session = Session::new();
    let file = session.file("a.rs", 10);
    session.bash("cat a.rs");
    fs::write(&file, "line\n".repeat(11)).unwrap();
    assert!(session.pre("Read", whole(&file)).is_none(), "size");

    session.bash("cat a.rs");
    let later = SystemTime::now() + Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert!(session.pre("Read", whole(&file)).is_none(), "time");
}

#[test]
fn a_compaction_or_a_clear_forgets_the_reads_and_another_start_does_not() {
    let session = Session::new();
    let file = session.file("a.rs", 10);
    let compacted = session.event("PostCompact", "", json!({}), None);
    session.bash("cat a.rs");
    session.guard().forget(&compacted);
    assert!(session.pre("Read", whole(&file)).is_none(), "PostCompact");

    for (source, forgets) in [("compact", true), ("clear", true), ("startup", false)] {
        session.bash("cat a.rs");
        let mut start = session.event("SessionStart", "", json!({}), None);
        start["source"] = json!(source);
        session.guard().forget_at_start(&start);
        assert_eq!(
            session.pre("Read", whole(&file)).is_none(),
            forgets,
            "{source}"
        );
    }
}

#[test]
fn the_refused_call_made_again_runs_once() {
    let session = Session::new();
    let file = session.file("a.rs", 100);
    session.bash("cat a.rs");
    assert!(session.pre("Read", whole(&file)).is_some());
    assert!(session.pre("Read", whole(&file)).is_none(), "made again");
    session.read(&file, json!({}), (1, 100, 100));
    assert!(session.pre("Read", whole(&file)).is_some(), "used up");

    assert!(session.pre("Read", read_of(&file, 1, 30)).is_some());
    assert!(
        session.pre("Read", read_of(&file, 31, 30)).is_some(),
        "another"
    );
    assert!(
        session.pre("Read", read_of(&file, 1, 30)).is_none(),
        "each refused call runs again, one refused after it too"
    );
    assert!(session.pre("Read", read_of(&file, 31, 30)).is_none());
}

#[test]
fn an_output_cut_short_or_failed_is_not_kept() {
    let session = Session::new();
    let file = session.file("a.rs", 3000);
    let cat = json!({"command": "cat a.rs"});
    let mut cut = shown_whole();
    cut["persistedOutputPath"] = json!("/home/me/.claude/tool-results/x.txt");
    let mut failed = shown_whole();
    failed["stderr"] = json!("cat: b.rs: No such file or directory");
    let mut stopped = shown_whole();
    stopped["interrupted"] = json!(true);
    let mut image = shown_whole();
    image["isImage"] = json!(true);
    for response in [cut, failed, stopped, image, json!({})] {
        session.post("Bash", cat.clone(), response.clone());
        assert!(session.pre("Bash", cat.clone()).is_none(), "{response}");
    }
    session.post("Read", whole(&file), json!({"type": "file_unchanged"}));
    assert!(session.pre("Read", whole(&file)).is_none(), "no text");

    session.read(&file, json!({}), (1, 2000, 3000));
    assert!(
        session.pre("Read", whole(&file)).is_none(),
        "stopped at 2000"
    );
    assert!(
        session.pre("Read", read_of(&file, 1500, 500)).is_none(),
        "a Read cut short is no read for an Edit"
    );
    let again = json!({"command": "sed -n 1500,1999p a.rs"});
    assert!(session.pre("Bash", again).is_some(), "printed again");
}

#[test]
fn a_file_outside_a_repository_or_ignored_by_git_runs() {
    let session = Session::new();
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("a.rs");
    fs::write(&file, "line\n").unwrap();
    let file = file.to_str().unwrap();
    session.read(file, json!({}), (1, 1, 1));
    assert!(session.pre("Read", whole(file)).is_none(), "outside");
    let kept = session.sessions.path().join("5e551on/reread-records");
    assert!(!kept.exists(), "nothing kept of a file outside");

    let git = tempfile::tempdir().unwrap();
    let init = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(git.path())
        .status();
    assert!(init.is_ok_and(|status| status.success()));
    fs::write(git.path().join(".gitignore"), "built.rs\n").unwrap();
    for name in ["built.rs", "kept.rs"] {
        let file = git.path().join(name);
        fs::write(&file, "line\n").unwrap();
        let file = file.to_str().unwrap();
        session.read(file, json!({}), (1, 1, 1));
        let refused = session.pre("Read", whole(file)).is_some();
        assert_eq!(refused, name == "kept.rs", "{name}");
    }
}

#[test]
fn another_tool_or_a_call_that_does_more_than_read_runs_and_is_not_kept() {
    let session = Session::new();
    let file = session.file("a.rs", 10);
    for tool in ["Edit", "Grep", "Write"] {
        session.post(tool, whole(&file), shown_whole());
        assert!(session.pre(tool, whole(&file)).is_none(), "{tool}");
    }
    assert!(session.pre("Read", whole(&file)).is_none(), "nothing kept");

    session.bash("cat a.rs && touch a.rs");
    assert!(session.pre("Read", whole(&file)).is_none(), "not kept");
    session.bash("cd . && cat a.rs");
    let cat = json!({"command": "cat a.rs"});
    assert!(session.pre("Bash", cat).is_some(), "a cd is no more");
    let mixed = json!({"command": "cat a.rs && cargo test"});
    assert!(session.pre("Bash", mixed).is_none(), "not refused");
}

#[test]
fn a_call_of_several_reads_is_refused_only_when_each_was_read() {
    let session = Session::new();
    session.file("a.rs", 10);
    session.file("b.rs", 10);
    let c = session.file("c.rs", 10);
    let a_modified = fs::metadata(session.repo.path().join("a.rs"))
        .unwrap()
        .modified()
        .unwrap();
    let c_file = fs::File::options().write(true).open(&c).unwrap();
    c_file.set_modified(a_modified).unwrap();
    session.bash("cat a.rs b.rs");
    let both = session
        .pre("Bash", json!({"command": "cat b.rs a.rs"}))
        .unwrap();
    assert!(both.contains("b.rs the whole file") && both.contains("a.rs the whole file"));
    let new = json!({"command": "cat a.rs c.rs"});
    assert!(session.pre("Bash", new).is_none());
}

#[test]
fn a_subagents_reads_are_its_own() {
    let session = Session::new();
    let file = session.file("a.rs", 10);
    session.bash("cat a.rs");
    assert!(session.pre_in("Read", whole(&file), Some("a1b2")).is_none());
    session.post_in(
        "Read",
        whole(&file),
        read_answer(&file, 1, 10, 10),
        Some("c3d4"),
    );
    assert!(session.pre_in("Read", whole(&file), Some("c3d4")).is_some());
    assert!(session.pre_in("Read", whole(&file), Some("a1b2")).is_none());
    assert!(
        session.pre("Read", whole(&file)).is_some(),
        "the session's own"
    );
}

#[test]
fn only_the_last_reads_up_to_the_cap_are_kept() {
    let session = Session::new();
    let wide = NARROW_LINES + 1;
    let file = session.file("a.rs", RECORDS_CAP + wide);
    for line in 1..=RECORDS_CAP + 1 {
        let end = line + wide - 1;
        session.bash(&format!("sed -n {line},{end}p a.rs"));
    }
    let wide = wide as u64;
    assert!(
        session.pre("Read", read_of(&file, 1, wide)).is_none(),
        "dropped"
    );
    assert!(
        session.pre("Read", read_of(&file, 2, wide)).is_some(),
        "kept"
    );
    let last = RECORDS_CAP as u64 + 1;
    assert!(session.pre("Read", read_of(&file, last, wide)).is_some());
}

#[test]
fn without_an_absolute_sessions_folder_nothing_is_kept_or_refused() {
    let session = Session::new();
    let file = session.file("a.rs", 10);
    let guard = RereadGuard::new(PathBuf::new());
    let mut post = session.event("PostToolUse", "Bash", json!({"command": "cat a.rs"}), None);
    post["tool_response"] = shown_whole();
    guard.record(&post);
    let pre = session.event("PreToolUse", "Read", whole(&file), None);
    assert!(guard.refusal(&pre).is_none());
    assert!(!Path::new("5e551on").exists());
}

#[cfg(unix)]
#[test]
fn the_reads_are_kept_private_and_without_the_text() {
    use std::os::unix::fs::PermissionsExt;
    let session = Session::new();
    session.file("a.rs", 10);
    session.bash("cat a.rs");
    let dir = session.sessions.path().join("5e551on");
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join("reread-records")), 0o600);
    let kept = fs::read_to_string(dir.join("reread-records")).unwrap();
    assert!(!kept.contains("line\n") && kept.lines().count() == 1);
}
