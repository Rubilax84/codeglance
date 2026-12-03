use codeglance::stats::{Counts, report, session};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A line of a transcript: an assistant message holding these calls.
fn calls(at: &str, tools: &[(&str, Value)]) -> String {
    let blocks: Vec<Value> = tools
        .iter()
        .enumerate()
        .map(|(n, (name, input))| {
            json!({"type": "tool_use", "id": format!("{at}-{n}"), "name": name, "input": input})
        })
        .collect();
    json!({"type": "assistant", "timestamp": at, "message": {"content": blocks}}).to_string()
}

struct Config {
    home: tempfile::TempDir,
    project: PathBuf,
}

impl Config {
    /// `~/.claude/projects/<slug>/` for a project `work/shop`.
    fn new() -> Config {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().canonicalize().unwrap().join("work/shop");
        fs::create_dir_all(&project).unwrap();
        Config { home, project }
    }

    fn sessions(&self) -> PathBuf {
        let slug: String = self
            .project
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let dir = self.home.path().join(".claude/projects").join(slug);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(&self, relative: &str, lines: &[String]) -> PathBuf {
        let path = self.sessions().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }
}

fn shop() -> (Config, PathBuf) {
    let config = Config::new();
    let main = config.write(
        "aaaa1111.jsonl",
        &[
            calls(
                "2026-12-01T10:00:00Z",
                &[
                    ("mcp__codeglance__find_symbol", json!({"name": "Cart"})),
                    ("Grep", json!({"pattern": "Cart"})),
                    ("Read", json!({"file_path": "a.ts"})),
                ],
            ),
            "not json".to_owned(),
            json!({"type": "api-request-blob", "message": {"content": [
                {"type": "tool_use", "id": "x", "name": "Grep", "input": {}}
            ]}})
            .to_string(),
            json!({"type": "user", "message": {"content": "grep everything"}}).to_string(),
            calls(
                "2026-12-03T09:00:00Z",
                &[
                    (
                        "Bash",
                        json!({"command": "codeglance review --diff origin/dev"}),
                    ),
                    ("Bash", json!({"command": "cargo test | grep FAIL"})),
                    ("Read", json!({"file_path": "a.ts", "offset": 10})),
                ],
            ),
            calls("2026-12-02T09:00:00Z", &[("LSP", json!({}))]),
        ],
    );
    config.write(
        "aaaa1111/subagents/agent-1.jsonl",
        &[calls(
            "2026-12-04T08:00:00Z",
            &[("Bash", json!({"command": "rg -l Cart"}))],
        )],
    );
    config.write("aaaa1111/subagents/notes.txt", &["x".to_owned()]);
    let elsewhere = config.write(
        "cccc3333.jsonl",
        &[calls("2026-12-01T00:00:00Z", &[("Grep", json!({}))])],
    );
    std::os::unix::fs::symlink(
        &elsewhere,
        config.sessions().join("aaaa1111/subagents/link.jsonl"),
    )
    .unwrap();
    (config, main)
}

#[test]
fn a_session_counts_its_lookups_and_its_subagents_and_nothing_else() {
    let (_config, main) = shop();
    let found = session(&main).unwrap();
    assert_eq!(found.name, "aaaa1111");
    assert_eq!(
        found.subagents, 1,
        "neither the .txt nor the link beside it is one"
    );
    assert_eq!(found.date, "2026-12-04", "the latest call, a subagent's");
    let mut codeglance = std::collections::BTreeMap::new();
    codeglance.insert("cli review".to_owned(), 1);
    codeglance.insert("find_symbol".to_owned(), 1);
    assert_eq!(
        found.counts,
        Counts {
            codeglance,
            grep: 1,
            grep_in_bash: 1,
            lsp: 1,
            read_whole: 1,
            read_range: 1,
        },
        "the request log's Grep, the user's words and the piped grep are none"
    );
}

#[test]
fn a_file_that_is_no_transcript_is_no_session() {
    let (config, _) = shop();
    let outside = config.home.path().join("loose.jsonl");
    fs::write(
        &outside,
        calls("2026-12-01T00:00:00Z", &[("Grep", json!({}))]),
    )
    .unwrap();
    assert!(
        session(&outside).is_none(),
        "not under a config's projects/"
    );
    assert!(session(Path::new("/nowhere/a.jsonl")).is_none());
    assert_eq!(report(&[outside]), "no session to count");
}

#[test]
fn the_report_has_a_line_a_session_and_the_share_of_codeglance() {
    let (config, main) = shop();
    let empty = config.write(
        "bbbb2222.jsonl",
        &[
            "{}".to_owned(),
            json!({"type": "assistant", "timestamp": "2026-12-09T00:00:00Z",
                "message": {"content": [{"type": "text", "text": "x", "said": "tool_use"}]}})
            .to_string(),
        ],
    );
    assert_eq!(
        report(&[main, empty.clone()]),
        "2 sessions and 1 subagent, newest first:\n  \
           aaaa1111  2026-12-04  codeglance 2  grep 2 (bash 1)  lsp 1  read 1 whole, 1 by range\n  \
           bbbb2222  no calls    codeglance 0  grep 0 (bash 0)  lsp 0  read 0 whole, 0 by range\n\
         all: codeglance 2  grep 2 (bash 1)  lsp 1  read 1 whole, 1 by range\n\
         codeglance: cli review 1, find_symbol 1\n\
         codeglance took 40% of the 5 lookups (codeglance, grep, lsp)"
    );
    assert_eq!(
        report(&[empty]),
        "1 session and 0 subagents, newest first:\n  \
           bbbb2222  no calls    codeglance 0  grep 0 (bash 0)  lsp 0  read 0 whole, 0 by range\n\
         all: codeglance 0  grep 0 (bash 0)  lsp 0  read 0 whole, 0 by range\n\
         no lookups to compare",
        "a message that only mentions a call dates nothing"
    );
}

#[test]
fn a_session_is_dated_by_its_latest_call_whatever_the_order() {
    let config = Config::new();
    let path = config.write(
        "dddd4444.jsonl",
        &[
            calls("2026-12-05T00:00:00Z", &[("Grep", json!({}))]),
            calls("2026-12-01T00:00:00Z", &[("Grep", json!({}))]),
        ],
    );
    assert_eq!(session(&path).unwrap().date, "2026-12-05");
}

#[test]
fn the_command_counts_the_project_it_runs_in() {
    let (config, _) = shop();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .arg("stats")
            .args(args)
            .env("HOME", config.home.path())
            .env_remove("CLAUDE_CONFIG_DIR")
            .current_dir(&config.project)
            .output()
            .unwrap()
    };
    let out = run(&[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).starts_with("2 sessions and 1 subagent"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!run(&["--sessions", "0"]).status.success());
}
