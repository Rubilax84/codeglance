//! A long file the context works on, and a context that ignores the
//! refusals: both read whole without a refusal.

use super::*;
use crate::board::{Board, Entry};
use crate::hook::board_memory::SELF_FILE;
use serde_json::json;
use std::fs;
use std::path::Path;

const SESSION: &str = "s1";
const NOW: u64 = 1_000;

struct Context {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Context {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        fs::create_dir_all(repo.path().join(".git")).unwrap();
        fs::create_dir_all(repo.path().join("src")).unwrap();
        Context {
            repo,
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn guard(&self) -> ReadGuard {
        ReadGuard::standard()
            .with_sessions(self.home.path().join("sessions"))
            .with_boards(Boards {
                dir: self.boards(),
                now: NOW,
            })
    }

    fn boards(&self) -> PathBuf {
        self.home.path().join("boards")
    }

    fn transcript(&self) -> PathBuf {
        self.home.path().join("p/abc.jsonl")
    }

    /// A long file with symbols, canonical.
    fn long(&self, name: &str) -> PathBuf {
        let file = self.repo.path().join("src").join(name);
        fs::write(&file, "export const x = 1;\n".repeat(LONG_FILE_LINES + 1)).unwrap();
        fs::canonicalize(file).unwrap()
    }

    fn read(&self, file: &Path, agent: Option<&str>) -> Value {
        let mut event = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Read",
            "tool_input": {"file_path": file},
            "cwd": self.repo.path(),
            "transcript_path": self.transcript(),
            "session_id": SESSION,
        });
        if let Some(agent) = agent {
            event["agent_id"] = json!(agent);
        }
        event
    }

    /// Writes `transcript` with a line calling `tool` on `file`.
    fn edited_in(&self, transcript: &Path, tool: &str, file: &Path) {
        let line = json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": "editing"},
            {"type": "tool_use", "name": tool, "input": {"file_path": file}},
        ]}});
        fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        let mut text = fs::read_to_string(transcript).unwrap_or_default();
        text.push_str(&format!("{line}\n"));
        fs::write(transcript, text).unwrap();
    }

    fn claim(&self, file: &str, by: &str, session: Option<&str>, until: u64) {
        let claim = Entry::claim(by, vec![file.to_owned()], "", 1, until, None).unwrap();
        Board::new(&self.boards(), self.repo.path())
            .append(&claim.with_session(session), self.repo.path())
            .unwrap();
    }

    fn refused(&self, event: &Value) -> bool {
        matches!(self.guard().verdict(event), Some(Verdict::Refuse(_)))
    }
}

#[test]
fn a_file_the_transcript_shows_this_context_changed_reads_whole() {
    let ctx = Context::new();
    let (edited, written, other) = (ctx.long("a.ts"), ctx.long("b.ts"), ctx.long("c.ts"));
    ctx.edited_in(&ctx.transcript(), "Edit", &edited);
    ctx.edited_in(&ctx.transcript(), "Write", &written);
    ctx.edited_in(&ctx.transcript(), "Read", &other);
    assert_eq!(ctx.guard().verdict(&ctx.read(&edited, None)), None);
    assert_eq!(ctx.guard().verdict(&ctx.read(&written, None)), None);
    assert!(ctx.refused(&ctx.read(&other, None)), "a read is no edit");
}

#[test]
fn a_subagent_is_judged_by_its_own_transcript() {
    let ctx = Context::new();
    let (parents, own) = (ctx.long("a.ts"), ctx.long("b.ts"));
    ctx.edited_in(&ctx.transcript(), "Edit", &parents);
    let subagent = ctx.home.path().join("p/abc/subagents/agent-x1.jsonl");
    ctx.edited_in(&subagent, "MultiEdit", &own);
    assert!(
        ctx.refused(&ctx.read(&parents, Some("x1"))),
        "its session's edit"
    );
    assert_eq!(ctx.guard().verdict(&ctx.read(&own, Some("x1"))), None);
    // Not a plain name: without the check it would lead to the session's
    // own transcript, which shows the edit of `parents`.
    fs::create_dir_all(ctx.home.path().join("p/abc/subagents/agent-x")).unwrap();
    assert!(
        ctx.refused(&ctx.read(&parents, Some("x/../../../abc"))),
        "an id that is no plain name reads no transcript"
    );
}

#[test]
fn a_file_the_session_or_its_name_claimed_reads_whole_and_another_s_claim_does_not() {
    let ctx = Context::new();
    let (by_session, by_name, by_other, ended) = (
        ctx.long("a.ts"),
        ctx.long("b.ts"),
        ctx.long("c.ts"),
        ctx.long("d.ts"),
    );
    ctx.claim("src/a.ts", "codex 1", Some(SESSION), NOW + 60);
    ctx.claim("src/b.ts", "me", None, NOW + 60);
    ctx.claim("src/c.ts", "other 2", Some("s2"), NOW + 60);
    ctx.claim("src/d.ts", "codex 1", Some(SESSION), NOW - 1);
    let event = ctx.read(&by_name, None);
    Memory::of(&ctx.home.path().join("sessions"), &event)
        .unwrap()
        .write(SELF_FILE, "me");
    assert_eq!(ctx.guard().verdict(&ctx.read(&by_session, None)), None);
    assert_eq!(ctx.guard().verdict(&event), None);
    assert!(ctx.refused(&ctx.read(&by_other, None)), "another's claim");
    assert!(
        ctx.refused(&ctx.read(&ended, None)),
        "a claim whose time ran out"
    );
}

#[test]
fn without_boards_only_the_transcript_tells() {
    let ctx = Context::new();
    let file = ctx.long("a.ts");
    ctx.claim("src/a.ts", "codex 1", Some(SESSION), NOW + 60);
    let guard = ReadGuard::standard().with_sessions(ctx.home.path().join("sessions"));
    assert!(matches!(
        guard.verdict(&ctx.read(&file, None)),
        Some(Verdict::Refuse(_))
    ));
}

#[test]
fn a_file_in_hand_does_not_count_in_the_lines_of_files_read_together() {
    let ctx = Context::new();
    let count = TOGETHER_LINES / LONG_FILE_LINES + 1;
    let files: Vec<PathBuf> = (0..count)
        .map(|at| {
            let file = ctx.repo.path().join(format!("src/f{at}.ts"));
            fs::write(&file, "export const x = 1;\n".repeat(LONG_FILE_LINES)).unwrap();
            fs::canonicalize(file).unwrap()
        })
        .collect();
    let names: Vec<String> = files
        .iter()
        .map(|file| file.display().to_string())
        .collect();
    let cat = |command: String| {
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": command},
            "cwd": ctx.repo.path(),
            "transcript_path": ctx.transcript(),
        })
    };
    assert!(ctx.refused(&cat(format!("cat {}", names.join(" ")))));
    ctx.edited_in(&ctx.transcript(), "Edit", &files[0]);
    assert!(
        !ctx.refused(&cat(format!("cat  {}", names.join(" ")))),
        "the rest stay under the lines together"
    );
}

#[test]
fn a_context_that_made_one_refused_call_again_is_still_refused() {
    let ctx = Context::new();
    let (first, second) = (ctx.long("a.ts"), ctx.long("b.ts"));
    let event = ctx.read(&first, None);
    assert!(ctx.refused(&event));
    assert_eq!(ctx.guard().verdict(&event), None, "the way past");
    assert!(ctx.refused(&ctx.read(&second, None)));
}

#[test]
fn a_context_that_made_two_refused_calls_again_reads_whole_with_the_outline_added() {
    let ctx = Context::new();
    let files = [
        ctx.long("a.ts"),
        ctx.long("b.ts"),
        ctx.long("c.ts"),
        ctx.long("d.ts"),
    ];
    for file in &files[..2] {
        let event = ctx.read(file, None);
        assert!(ctx.refused(&event));
        assert_eq!(ctx.guard().verdict(&event), None);
    }
    let third = ctx.read(&files[2], None);
    let Some(Verdict::Note(outline)) = ctx.guard().verdict(&third) else {
        panic!("runs with a note");
    };
    assert!(outline.contains("const x"), "{outline}");
    assert!(!outline.contains(WAY_PAST), "no refusal words: {outline}");
    assert_eq!(
        ctx.guard().verdict(&third),
        None,
        "its outline was shown: no second note"
    );
    assert_eq!(
        ctx.guard().refusal(&ctx.read(&files[3], None)),
        None,
        "a note is no refusal"
    );
    let other_agent = ctx.read(&files[2], Some("x9"));
    assert!(ctx.refused(&other_agent), "a subagent counts its own");
}
