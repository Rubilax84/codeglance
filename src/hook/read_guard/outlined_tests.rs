use super::outlined::OUTLINED_CAP;
use super::*;
use serde_json::json;
use std::fs;
use std::path::Path;

const TRANSCRIPT: &str = "/t/abc.jsonl";

/// A repository with long source files and a sessions folder.
struct Context {
    repo: tempfile::TempDir,
    sessions: tempfile::TempDir,
}

impl Context {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        crate::hook::tests::mark_repository(repo.path());
        Context {
            repo,
            sessions: tempfile::tempdir().unwrap(),
        }
    }

    fn guard(&self) -> ReadGuard {
        ReadGuard::standard().with_sessions(self.sessions.path().to_path_buf())
    }

    /// `name` of `lines` lines that the outliner finds a symbol in.
    fn file(&self, name: &str, lines: usize) -> PathBuf {
        let file = self.repo.path().join(name);
        fs::write(&file, "export const x = 1;\n".repeat(lines)).unwrap();
        file
    }

    fn long(&self, name: &str) -> PathBuf {
        self.file(name, LONG_FILE_LINES + 1)
    }

    fn event(&self, tool: &str, input: Value, transcript: &str, agent: Option<&str>) -> Value {
        let mut event = json!({
            "tool_name": tool,
            "tool_input": input,
            "cwd": self.repo.path(),
            "transcript_path": transcript,
        });
        if let Some(agent) = agent {
            event["agent_id"] = json!(agent);
        }
        event
    }

    fn read(&self, file: &Path, extra: Value) -> Value {
        let mut input = json!({"file_path": file});
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        self.event("Read", input, TRANSCRIPT, None)
    }

    fn refused(&self, event: &Value) -> bool {
        self.guard().refusal(event).is_some()
    }

    /// Whole reads that differ from each other, so none is the hatch's.
    fn whole(&self, file: &Path, variant: u64) -> Value {
        self.read(file, json!({"offset": 1, "limit": 10_000 + variant}))
    }

    fn post(&self, tool: &str, input: Value, response: Value) {
        let mut event = self.event(tool, input, TRANSCRIPT, None);
        event["tool_response"] = response;
        record_outlines(self.sessions.path(), &event);
    }

    fn outlined_by_bash(&self, command: &str) {
        self.post("Bash", json!({"command": command}), shown_whole());
    }
}

fn shown_whole() -> Value {
    json!({"stdout": "src/long.ts\n", "stderr": "", "interrupted": false, "isImage": false})
}

fn mcp_ok() -> Value {
    json!({"content": [{"type": "text", "text": "outline"}]})
}

#[test]
fn a_refusal_with_an_outline_lets_a_different_whole_read_of_it_run() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    assert!(ctx.refused(&ctx.read(&file, json!({}))));
    assert!(!ctx.refused(&ctx.whole(&file, 1)), "not the same call");
    assert!(!ctx.refused(&ctx.whole(&file, 2)), "and not used up");
    assert!(!ctx.refused(&ctx.read(&file, json!({}))));
}

#[test]
fn a_range_of_most_of_the_file_runs_after_the_outline() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    let range = ctx.read(&file, json!({"offset": 1, "limit": LONG_FILE_LINES}));
    assert!(ctx.refused(&range));
    let other = ctx.read(&file, json!({"offset": 2, "limit": LONG_FILE_LINES - 1}));
    assert!(!ctx.refused(&other));
}

#[test]
fn a_bash_whole_read_runs_after_the_outline_too() {
    let ctx = Context::new();
    ctx.long("long.ts");
    let cat = ctx.event("Bash", json!({"command": "cat long.ts"}), TRANSCRIPT, None);
    assert!(ctx.refused(&cat));
    let again = ctx.event("Bash", json!({"command": "cat  long.ts"}), TRANSCRIPT, None);
    assert!(!ctx.refused(&again));
}

#[test]
fn codeglance_file_in_bash_outlines_for_the_first_whole_read() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    ctx.outlined_by_bash("codeglance file long.ts");
    assert!(!ctx.refused(&ctx.read(&file, json!({}))));
}

#[test]
fn codeglance_file_after_a_cd_outlines_the_file_there() {
    let ctx = Context::new();
    fs::create_dir(ctx.repo.path().join("src")).unwrap();
    let file = ctx.long("src/long.ts");
    ctx.outlined_by_bash("cd src && codeglance file long.ts");
    assert!(!ctx.refused(&ctx.read(&file, json!({}))));
}

#[test]
fn map_file_of_the_mcp_server_outlines_for_the_first_whole_read() {
    for tool in [
        "mcp__codeglance__map_file",
        "mcp__plugin_x_codeglance__map_file",
    ] {
        let ctx = Context::new();
        fs::create_dir(ctx.repo.path().join("src")).unwrap();
        let file = ctx.long("src/long.ts");
        ctx.post(tool, json!({"path": "src/long.ts"}), mcp_ok());
        assert!(!ctx.refused(&ctx.read(&file, json!({}))), "{tool}");
    }
}

#[test]
fn another_tool_named_map_file_outlines_nothing() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    ctx.post("mcp__other__map_file", json!({"path": "long.ts"}), mcp_ok());
    ctx.post(
        "mcp__codeglance__map_project",
        json!({"path": "long.ts"}),
        mcp_ok(),
    );
    assert!(ctx.refused(&ctx.read(&file, json!({}))));
}

#[test]
fn a_different_file_is_still_refused() {
    let ctx = Context::new();
    let outlined = ctx.long("long.ts");
    let other = ctx.long("other.ts");
    ctx.outlined_by_bash("codeglance file long.ts");
    assert!(!ctx.refused(&ctx.read(&outlined, json!({}))));
    assert!(ctx.refused(&ctx.read(&other, json!({}))));
}

#[test]
fn a_file_changed_after_its_outline_is_refused_again() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    ctx.outlined_by_bash("codeglance file long.ts");
    assert!(!ctx.refused(&ctx.read(&file, json!({}))));
    let size = ctx.long("long.ts");
    fs::write(&size, "export const x = 1;\n".repeat(LONG_FILE_LINES + 2)).unwrap();
    assert!(ctx.refused(&ctx.read(&file, json!({}))), "a new size");
    assert!(
        !ctx.refused(&ctx.whole(&file, 1)),
        "outlined by that refusal"
    );
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert!(ctx.refused(&ctx.whole(&file, 2)), "a new modification time");
}

#[test]
fn a_refusal_without_an_outline_records_nothing() {
    let ctx = Context::new();
    let mut binary = b"\0".to_vec();
    binary.extend_from_slice(&b"export const x = 1;\n".repeat(LONG_FILE_LINES + 1));
    let files = [
        ("bin.ts", binary),
        (
            "comments.ts",
            "// c\n".repeat(LONG_FILE_LINES + 1).into_bytes(),
        ),
    ];
    for (name, bytes) in files {
        let file = ctx.repo.path().join(name);
        fs::write(&file, bytes).unwrap();
        assert!(ctx.refused(&ctx.read(&file, json!({}))), "{name}");
        assert!(ctx.refused(&ctx.whole(&file, 1)), "{name} still");
    }
    assert!(!ctx.sessions.path().join("abc/outlined-files").exists());
}

#[test]
fn a_failing_outliner_records_nothing() {
    use crate::outline::{Outliner, Parsed};
    struct Failing;
    impl Outliner for Failing {
        fn language(&self) -> &'static str {
            "typescript"
        }
        fn supports(&self, path: &str) -> bool {
            path.ends_with(".ts")
        }
        fn read(&self, _source: &str) -> anyhow::Result<Parsed> {
            anyhow::bail!("parser failed")
        }
    }
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    let guard = ReadGuard::new(Outliners::new(vec![Box::new(Failing)]))
        .with_sessions(ctx.sessions.path().to_path_buf());
    assert!(guard.refusal(&ctx.read(&file, json!({}))).is_some());
    assert!(guard.refusal(&ctx.whole(&file, 1)).is_some());
}

#[test]
fn a_file_outlined_does_not_count_in_the_lines_of_files_read_together() {
    let ctx = Context::new();
    let names = ["a.ts", "b.ts", "c.ts", "d.ts", "e.ts"];
    // Five pass the lines together, four do not, and none is long alone.
    let each = TOGETHER_LINES / names.len() + 1;
    assert!(each <= LONG_FILE_LINES && (names.len() - 1) * each <= TOGETHER_LINES);
    for name in names {
        ctx.file(name, each);
    }
    let cat = |command: &str| ctx.event("Bash", json!({"command": command}), TRANSCRIPT, None);
    let reason = ctx
        .guard()
        .refusal(&cat("cat a.ts b.ts c.ts d.ts e.ts"))
        .unwrap();
    let together = format!("{} lines together", names.len() * each);
    assert!(reason.contains(&together), "{reason}");
    ctx.outlined_by_bash("codeglance file a.ts");
    assert!(
        !ctx.refused(&cat("cat  a.ts b.ts c.ts d.ts e.ts")),
        "the rest are not past the lines together"
    );
    assert!(
        ctx.refused(&cat("cat b.ts c.ts d.ts e.ts b.ts")),
        "the others still count"
    );
}

#[test]
fn a_long_file_outlined_and_a_long_one_not_refuses_only_the_second() {
    let ctx = Context::new();
    ctx.long("a.ts");
    ctx.long("b.ts");
    ctx.outlined_by_bash("codeglance file a.ts");
    let cat = ctx.event(
        "Bash",
        json!({"command": "cat a.ts b.ts"}),
        TRANSCRIPT,
        None,
    );
    let reason = ctx.guard().refusal(&cat).unwrap();
    assert!(reason.starts_with("b.ts is "), "{reason}");
}

#[test]
fn another_context_is_still_refused() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    ctx.outlined_by_bash("codeglance file long.ts");
    let inputs = json!({"file_path": file});
    let other_session = ctx.event("Read", inputs.clone(), "/t/other.jsonl", None);
    let subagent = ctx.event("Read", inputs, TRANSCRIPT, Some("sub1"));
    assert!(ctx.refused(&other_session));
    assert!(ctx.refused(&subagent));
}

#[test]
fn a_compaction_forgets_the_outlines() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    ctx.outlined_by_bash("codeglance file long.ts");
    assert!(!ctx.refused(&ctx.read(&file, json!({}))));
    let compact = ctx.event("", json!({}), TRANSCRIPT, None);
    super::forget_outlines(ctx.sessions.path(), &compact);
    assert!(ctx.refused(&ctx.read(&file, json!({}))));
}

#[test]
fn a_session_started_after_a_compaction_or_a_clear_forgets_the_outlines_and_another_keeps_them() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    ctx.outlined_by_bash("codeglance file long.ts");
    for source in ["startup", "resume"] {
        let mut start = ctx.event("", json!({}), TRANSCRIPT, None);
        start["source"] = json!(source);
        super::forget_outlines_at_start(ctx.sessions.path(), &start);
        assert!(!ctx.refused(&ctx.read(&file, json!({}))), "{source}");
    }
    // Each read its own call: the same call refused just before would run.
    for (source, read) in [("compact", json!({})), ("clear", json!({"offset": 1}))] {
        let mut start = ctx.event("", json!({}), TRANSCRIPT, None);
        start["source"] = json!(source);
        super::forget_outlines_at_start(ctx.sessions.path(), &start);
        assert!(ctx.refused(&ctx.read(&file, read)), "{source}");
        ctx.outlined_by_bash("codeglance file long.ts");
    }
}

#[test]
fn only_the_newest_files_are_kept() {
    let ctx = Context::new();
    let first = ctx.long("f0.ts");
    for at in 1..=OUTLINED_CAP {
        ctx.long(&format!("f{at}.ts"));
        ctx.outlined_by_bash(&format!("codeglance file f{at}.ts"));
    }
    let last = ctx.repo.path().join(format!("f{OUTLINED_CAP}.ts"));
    ctx.outlined_by_bash("codeglance file f0.ts");
    assert!(!ctx.refused(&ctx.read(&first, json!({}))));
    assert!(!ctx.refused(&ctx.read(&last, json!({}))));
    let oldest = ctx.repo.path().join("f1.ts");
    assert!(
        ctx.refused(&ctx.read(&oldest, json!({}))),
        "dropped as the oldest"
    );
}

#[test]
fn an_outline_shown_twice_takes_one_place() {
    let ctx = Context::new();
    let file = ctx.long("a.ts");
    for _ in 0..3 {
        ctx.outlined_by_bash("codeglance file a.ts");
    }
    let records = fs::read_to_string(ctx.sessions.path().join("abc/outlined-files")).unwrap();
    assert_eq!(records.lines().count(), 1, "{records}");
    assert!(!ctx.refused(&ctx.read(&file, json!({}))));
}

#[test]
fn a_failed_or_cut_short_outline_records_nothing() {
    let ctx = Context::new();
    let file = ctx.long("long.ts");
    let bash = |command: &str, response: Value| {
        ctx.post("Bash", json!({"command": command}), response);
    };
    let ok = shown_whole();
    let mut stderr = ok.clone();
    stderr["stderr"] = json!("error: no such file");
    let mut empty = ok.clone();
    empty["stdout"] = json!("");
    let mut interrupted = ok.clone();
    interrupted["interrupted"] = json!(true);
    let mut persisted = ok.clone();
    persisted["persistedOutputPath"] = json!("/tmp/out");
    for response in [stderr, empty, interrupted, persisted] {
        bash("codeglance file long.ts", response);
    }
    bash("codeglance file long.ts | head -3", ok.clone());
    bash("codeglance file long.ts > out.txt", ok.clone());
    bash("codeglance file missing.ts", ok.clone());
    bash("codeglance find long.ts", ok);
    ctx.post(
        "mcp__codeglance__map_file",
        json!({"path": "long.ts"}),
        json!({"isError": true, "content": []}),
    );
    ctx.post(
        "mcp__codeglance__map_file",
        json!({"path": "long.ts"}),
        Value::Null,
    );
    let kept = ctx.sessions.path().join("abc/outlined-files");
    assert!(!kept.exists(), "no record of any of them");
    assert!(ctx.refused(&ctx.read(&file, json!({}))));
}

#[test]
fn two_long_files_both_outlined_run_in_one_call() {
    let ctx = Context::new();
    ctx.long("a.ts");
    ctx.long("b.ts");
    ctx.outlined_by_bash("codeglance file a.ts");
    ctx.outlined_by_bash("codeglance file b.ts");
    let cat = ctx.event(
        "Bash",
        json!({"command": "cat a.ts b.ts"}),
        TRANSCRIPT,
        None,
    );
    assert!(!ctx.refused(&cat));
}

#[test]
fn a_file_of_the_same_size_and_time_as_an_outlined_one_is_not_outlined() {
    let ctx = Context::new();
    let (outlined, other) = (ctx.long("a.ts"), ctx.long("b.ts"));
    let same = fs::metadata(&outlined).unwrap().modified().unwrap();
    for file in [&outlined, &other] {
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(same)
            .unwrap();
    }
    ctx.outlined_by_bash("codeglance file a.ts");
    assert!(!ctx.refused(&ctx.read(&outlined, json!({}))));
    assert!(ctx.refused(&ctx.read(&other, json!({}))));
}

#[test]
fn map_file_of_another_repository_outlines_its_file_not_the_one_here() {
    let ctx = Context::new();
    let here = ctx.long("long.ts");
    let other = Context::new();
    let there = other.long("long.ts");
    let repo = other.repo.path().to_str().unwrap();
    ctx.post(
        "mcp__codeglance__map_file",
        json!({"path": "long.ts", "repo": repo}),
        mcp_ok(),
    );
    assert!(!ctx.refused(&ctx.whole(&there, 1)));
    assert!(ctx.refused(&ctx.whole(&here, 2)));
}

#[test]
fn map_file_with_a_relative_repo_outlines_nothing() {
    let ctx = Context::new();
    let here = ctx.long("long.ts");
    ctx.post(
        "mcp__codeglance__map_file",
        json!({"path": "long.ts", "repo": "relative/repo"}),
        mcp_ok(),
    );
    assert!(ctx.refused(&ctx.whole(&here, 1)));
}
