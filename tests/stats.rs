use codeglance::stats::{Breakdown, Bucket, Counts, Turns, report, report_json, session};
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

/// A line of a transcript: the user turn holding these answers.
fn answers(results: &[(&str, Value)]) -> String {
    let blocks: Vec<Value> = results
        .iter()
        .map(|(id, content)| json!({"type": "tool_result", "tool_use_id": id, "content": content}))
        .collect();
    json!({"type": "user", "message": {"content": blocks}}).to_string()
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
            answers(&[
                ("2026-12-01T10:00:00Z-0", json!("abcd")),
                (
                    "2026-12-01T10:00:00Z-1",
                    json!([{"type": "text", "text": "12345"}, {"type": "text", "text": 7},
                        {"type": "image", "source": {"data": "aGVsbG8gd29ybGQ="}}]),
                ),
                ("2026-12-01T10:00:00Z-2", json!("0123456789")),
            ]),
            answers(&[
                ("2026-12-01T10:00:00Z-0", json!("answered twice")),
                ("never-asked", json!("no call of this transcript")),
            ]),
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
            answers(&[("2026-12-03T09:00:00Z-1", json!("ok"))]),
            calls("2026-12-02T09:00:00Z", &[("LSP", json!({}))]),
            answers(&[("2026-12-02T09:00:00Z-0", Value::Null)]),
        ],
    );
    config.write(
        "aaaa1111/subagents/agent-1.jsonl",
        &[
            calls(
                "2026-12-04T08:00:00Z",
                &[("Bash", json!({"command": "rg -l Cart"}))],
            ),
            answers(&[("2026-12-04T08:00:00Z-0", json!("a.ts\n"))]),
        ],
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
            output: [
                ("codeglance", 4),
                ("grep", 5),
                ("grep_in_bash", 5),
                ("lsp", 0),
                ("other", 2),
                ("read_whole", 10),
            ]
            .into(),
            breakdown: Breakdown {
                other: [("cargo".to_owned(), Bucket { calls: 1, bytes: 2 })].into(),
                read_by_ext: [(
                    "code",
                    Bucket {
                        calls: 2,
                        bytes: 10
                    }
                )]
                .into(),
                main: Turns {
                    transcripts: 1,
                    turns: 3,
                },
                subagent: Turns {
                    transcripts: 1,
                    turns: 1,
                },
            },
        },
        "the request log's Grep, the user's words and the piped grep are none; \
         an answer counts once, by its text, under its own call's kind"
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
         answers: codeglance 4 B  grep 10 B (bash 5 B)  lsp 0 B  read 10 B whole, 0 B by range  \
         everything else 2 B\n\
         reads: code 2 calls (10 B)\n\
         Where the rest went:\n  \
           cargo  1 call, 2 B\n\
         turns: main 4 turns (2 transcripts), subagent 1 turn (1 transcript)\n\
         codeglance took 40% of the 5 lookups (codeglance, grep, lsp)"
    );
    assert_eq!(
        report(&[empty]),
        "1 session and 0 subagents, newest first:\n  \
           bbbb2222  no calls    codeglance 0  grep 0 (bash 0)  lsp 0  read 0 whole, 0 by range\n\
         all: codeglance 0  grep 0 (bash 0)  lsp 0  read 0 whole, 0 by range\n\
         turns: main 1 turn (1 transcript), subagent 0 turns (0 transcripts)\n\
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

/// `codeglance stats` with these arguments, `HOME` the config's.
fn stats_in(config: &Config, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("stats")
        .args(args)
        .env("HOME", config.home.path())
        .env_remove("CLAUDE_CONFIG_DIR")
        .current_dir(&config.project)
        .output()
        .unwrap()
}

fn json_of(out: &std::process::Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// The shop's sessions, a second project's recent one and an old one, and
/// a project folder that is a link out of the config.
fn two_projects() -> (Config, PathBuf, tempfile::TempDir) {
    let (config, _) = shop();
    let projects = config.home.path().join(".claude/projects");
    let other = projects.join("-other");
    fs::create_dir_all(&other).unwrap();
    fs::write(
        other.join("eeee5555.jsonl"),
        calls(
            "2026-12-04T00:00:00Z",
            &[("Read", json!({"file_path": "b.ts", "limit": 5}))],
        ),
    )
    .unwrap();
    let old = other.join("ffff6666.jsonl");
    fs::write(&old, calls("2026-10-01T00:00:00Z", &[("Grep", json!({}))])).unwrap();
    let month_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 24 * 3600);
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(month_ago)
        .unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(
        outside.path().join("gggg7777.jsonl"),
        calls("2026-12-04T00:00:00Z", &[("Grep", json!({}))]),
    )
    .unwrap();
    std::os::unix::fs::symlink(outside.path(), projects.join("-linked")).unwrap();
    let dir = config.home.path().join(".claude");
    (config, dir, outside)
}

/// Every project's sessions written in the window, subagents included, as
/// one JSON object; an older session only in a wider window, and a project
/// folder that is a link never.
#[test]
fn stats_counts_a_config_dir_s_recent_sessions_as_json() {
    let (config, dir, _outside) = two_projects();
    let dir = dir.to_str().unwrap();
    let week = json_of(&stats_in(&config, &["--config-dir", dir, "--json"]));
    assert_eq!(
        week,
        json!({
            "sessions": 3,
            "subagents": 1,
            "codeglance_calls": 2,
            "codeglance_by_tool": {"cli review": 1, "find_symbol": 1},
            "grep_calls": 3,
            "grep_in_bash_calls": 1,
            "lsp_calls": 1,
            "whole_file_reads": 1,
            "ranged_reads": 2,
            "output_bytes": {"codeglance": 4, "grep": 5, "grep_in_bash": 5, "lsp": 0, "other": 2, "read_whole": 10},
            "other_by_key": {"cargo": {"calls": 1, "bytes": 2}},
            "read_by_ext": {"code": {"calls": 3, "bytes": 10}},
            "turns": {
                "main": {"transcripts": 3, "turns": 5},
                "subagent": {"transcripts": 1, "turns": 1},
            },
        }),
        "the default window is 7 days"
    );
    let two_months = json_of(&stats_in(
        &config,
        &["--config-dir", dir, "--days", "60", "--json"],
    ));
    assert_eq!(two_months["sessions"], 4);
    assert_eq!(two_months["grep_calls"], 4);
    let ever = json_of(&stats_in(
        &config,
        &[
            "--config-dir",
            dir,
            "--days",
            &u64::MAX.to_string(),
            "--json",
        ],
    ));
    assert_eq!(
        ever["sessions"], 4,
        "a window past the epoch is all of them"
    );
    let text = stats_in(&config, &["--config-dir", dir]);
    assert!(
        String::from_utf8_lossy(&text.stdout).starts_with("3 sessions and 1 subagent"),
        "without --json, the text report: {}",
        String::from_utf8_lossy(&text.stdout)
    );
}

/// `--json` alone counts the project's latest sessions as the text does.
#[test]
fn stats_json_without_a_config_dir_counts_the_project() {
    let (config, _) = shop();
    let counted = json_of(&stats_in(&config, &["--json"]));
    assert_eq!(counted["sessions"], 2);
    assert_eq!(counted["subagents"], 1);
    assert_eq!(counted["codeglance_calls"], 2);
}

/// A path that is not a directory, or not a Claude Code configuration, is
/// refused; one with no projects yet has no sessions; `--days` belongs to
/// `--config-dir`, and `--sessions` does not go with it.
#[test]
fn stats_refuses_what_is_no_config_dir_and_flags_that_do_not_go_together() {
    let (config, dir, _outside) = two_projects();
    let refused = |args: &[&str], said: &str| {
        let out = stats_in(&config, args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?}");
        assert!(stderr.contains(said), "{args:?}: {stderr}");
    };
    let file = dir.join("settings.json");
    fs::write(&file, "{}").unwrap();
    refused(
        &["--config-dir", file.to_str().unwrap()],
        "is not a directory",
    );
    refused(&["--config-dir", "/no/such/dir"], "is not a directory");
    let plain = config.home.path().join("plain");
    fs::create_dir_all(plain.join("projects")).unwrap();
    refused(
        &["--config-dir", plain.to_str().unwrap()],
        "is not a Claude Code configuration",
    );
    refused(&["--config-dir", "/"], "is not a Claude Code configuration");
    refused(&["--days", "3"], "--config-dir");
    let dir = dir.to_str().unwrap();
    refused(&["--config-dir", dir, "--sessions", "2"], "cannot be used");
    refused(&["--config-dir", dir, "--days", "0"], "invalid value");
    let empty = config.home.path().join(".claude-empty");
    fs::create_dir_all(&empty).unwrap();
    let none = json_of(&stats_in(
        &config,
        &["--config-dir", empty.to_str().unwrap(), "--json"],
    ));
    assert_eq!(none["sessions"], 0);
    assert_eq!(none["codeglance_by_tool"], json!({}));
}

/// Only the folders right in `projects/` are listed, never a link to one,
/// and only the transcripts written since the time given.
#[test]
fn a_config_dir_s_transcripts_are_its_own_and_in_the_window() {
    use codeglance::recall::project::transcripts_since;
    let (_config, dir, outside) = two_projects();
    let names = |since| -> Vec<String> {
        let mut names: Vec<String> = transcripts_since(&dir, since)
            .unwrap()
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let week_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7 * 24 * 3600);
    assert_eq!(
        names(week_ago),
        ["aaaa1111.jsonl", "cccc3333.jsonl", "eeee5555.jsonl"]
    );
    assert_eq!(names(std::time::SystemTime::UNIX_EPOCH).len(), 4);
    assert!(outside.path().join("gggg7777.jsonl").exists());
}

#[test]
fn report_and_json_break_down_rest_and_turns_without_leaking_text() {
    let config = Config::new();
    let main = config.write(
        "eeee1111.jsonl",
        &[
            calls(
                "2026-12-05T10:00:00Z",
                &[
                    (
                        "Bash",
                        json!({"command": "git diff --stat /secret/path/token_xyz"}),
                    ),
                    ("Read", json!({"file_path": "/secret/dir/private_notes.md"})),
                    (
                        "Read",
                        json!({"file_path": "/secret/dir/app.log", "offset": 1}),
                    ),
                    ("Edit", json!({"file_path": "/secret/dir/secret.rs"})),
                    ("mcp__linear__secret_tool", json!({"query": "confidential"})),
                ],
            ),
            answers(&[
                ("2026-12-05T10:00:00Z-0", json!("x".repeat(100))),
                ("2026-12-05T10:00:00Z-1", json!("m".repeat(50))),
                ("2026-12-05T10:00:00Z-2", json!("l".repeat(30))),
                (
                    "2026-12-05T10:00:00Z-3",
                    json!("secret_answer_body".repeat(12)),
                ),
                ("2026-12-05T10:00:00Z-4", json!("0123456789")),
            ]),
            json!({
                "type": "assistant",
                "timestamp": "2026-12-05T10:01:00Z",
                "message": {"content": [{"type": "text", "text": "done"}]}
            })
            .to_string(),
        ],
    );
    config.write(
        "eeee1111/subagents/sub-1.jsonl",
        &[
            calls("2026-12-05T10:02:00Z", &[("Grep", json!({}))]),
            json!({"type": "assistant", "message": {"content": "summary"}}).to_string(),
        ],
    );
    config.write(
        "eeee1111/subagents/sub-2.jsonl",
        &[calls("2026-12-05T10:03:00Z", &[("Grep", json!({}))])],
    );

    let text = report(std::slice::from_ref(&main));
    let json_text = report_json(&[main]);
    let parsed: Value = serde_json::from_str(&json_text).unwrap();

    for leaked in [
        "/secret/",
        "token_xyz",
        "private_notes",
        "secret_answer_body",
        "secret_tool",
        "confidential",
    ] {
        assert!(!text.contains(leaked), "text leaked {leaked}: {text}");
        assert!(
            !json_text.contains(leaked),
            "json leaked {leaked}: {json_text}"
        );
    }

    let rest: Vec<&str> = text
        .lines()
        .skip_while(|line| *line != "Where the rest went:")
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .collect();
    assert_eq!(
        rest,
        [
            "  Edit  1 call, 216 B",
            "  git diff  1 call, 100 B",
            "  mcp__linear  1 call, 10 B",
        ]
    );
    assert!(text.contains("reads: md 1 call (50 B), log 1 call (30 B)"));
    assert!(text.contains("turns: main 2 turns (1 transcript), subagent 3 turns (2 transcripts)"));

    assert_eq!(
        parsed["other_by_key"],
        json!({
            "Edit": {"calls": 1, "bytes": 216},
            "git diff": {"calls": 1, "bytes": 100},
            "mcp__linear": {"calls": 1, "bytes": 10},
        })
    );
    assert_eq!(
        parsed["read_by_ext"],
        json!({
            "md": {"calls": 1, "bytes": 50},
            "log": {"calls": 1, "bytes": 30},
        })
    );
    assert_eq!(
        parsed["turns"],
        json!({
            "main": {"transcripts": 1, "turns": 2},
            "subagent": {"transcripts": 2, "turns": 3},
        })
    );
}
