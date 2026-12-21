use codeglance::sessions::arm::Arm;
use codeglance::stats::{
    Arms, Breakdown, Bucket, Cost, Counts, Episodes, Turns, Window, report, report_json, session,
};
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

/// A line of a transcript: a real user prompt holding text.
fn prompt(at: &str, text: &str) -> String {
    json!({
        "type": "user",
        "timestamp": at,
        "message": {"content": [{"type": "text", "text": text}]}
    })
    .to_string()
}

/// A line of a transcript: an assistant message with a model and tool calls.
fn model_calls(at: &str, model: &str, tools: &[(&str, Value)]) -> String {
    let blocks: Vec<Value> = tools
        .iter()
        .enumerate()
        .map(|(n, (name, input))| {
            json!({"type": "tool_use", "id": format!("{at}-{n}"), "name": name, "input": input})
        })
        .collect();
    json!({
        "type": "assistant",
        "timestamp": at,
        "message": {"model": model, "content": blocks}
    })
    .to_string()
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
        self.sessions_in(".claude")
    }

    /// The project's folder of sessions in the profile `profile` of home.
    fn sessions_in(&self, profile: &str) -> PathBuf {
        let slug: String = self
            .project
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let dir = self.home.path().join(profile).join("projects").join(slug);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The only folder on `PATH` when the command runs: empty, so no envai,
    /// until a test puts a stand-in there.
    fn bin(&self) -> PathBuf {
        let bin = self.home.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        bin
    }

    /// A stand-in `envai` running the shell `script`.
    fn envai(&self, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let envai = self.bin().join("envai");
        fs::write(&envai, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&envai, fs::Permissions::from_mode(0o755)).unwrap();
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

/// The hints a session was given about repositories outside its reach are
/// counted from its folder, and shown only when there were some.
#[test]
fn a_session_s_hints_outside_its_reach_are_counted_from_its_folder() {
    let (_config, main) = shop();
    let kept = tempfile::tempdir().unwrap();
    let hinted = |kept: Option<&Path>| session(&main, Window::Whole, kept).unwrap();
    assert_eq!(hinted(Some(kept.path())).counts.hinted_outside, 0);
    let folder = kept.path().join("aaaa1111");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(codeglance::sessions::outside_hints::FILE), "2").unwrap();
    assert_eq!(
        hinted(None).counts.hinted_outside,
        0,
        "no folders to look in"
    );
    let found = hinted(Some(kept.path()));
    assert_eq!(found.counts.hinted_outside, 2);
    let text = codeglance::stats::report_of(std::slice::from_ref(&found));
    assert!(text.contains("hinted outside reach 2"), "{text}");
    let json: Value = serde_json::from_str(&codeglance::stats::report_json_of(&[found])).unwrap();
    assert_eq!(json["hinted_outside_reach"], 2);
    let none = codeglance::stats::report_of(&[hinted(None)]);
    assert!(!none.contains("hinted outside"), "{none}");
}

/// A subagent counts in the arm kept in its folder; one with no arm kept,
/// or with no folders to look in, in none.
#[test]
fn a_session_s_subagents_count_in_the_arm_each_was_drawn_into() {
    let (_config, main) = shop();
    let kept = tempfile::tempdir().unwrap();
    let arms = |kept: Option<&Path>| session(&main, Window::Whole, kept).unwrap().arms;
    assert!(arms(Some(kept.path())).is_empty(), "no arm kept");
    Arm::Orientation.record(kept.path(), "aaaa1111", "1");
    let found = session(&main, Window::Whole, Some(kept.path())).unwrap();
    let mut expected = Arms::default();
    let mut subagent = Counts {
        grep_in_bash: 1,
        ..Counts::default()
    };
    subagent.add_output("grep_in_bash", 5);
    subagent.breakdown.record_transcript(true, 1);
    expected.add(Arm::Orientation, &subagent);
    assert_eq!(found.arms, expected);
    assert_eq!(found.subagents, Some(1));
    assert_eq!(found.counts.grep_in_bash, 1, "the session still counts it");
    assert!(arms(None).is_empty(), "no folders: no arms");
    let text = report(
        std::slice::from_ref(&main),
        Window::Whole,
        Some(kept.path()),
    );
    assert!(
        text.contains("Orientation experiment, subagents by arm:\n  orientation  subagents 1  codeglance 0% of 1 lookups"),
        "{text}"
    );
    assert!(
        !report(std::slice::from_ref(&main), Window::Whole, None)
            .contains("Orientation experiment"),
        "no arms, no lines"
    );
}

#[test]
fn a_session_counts_its_lookups_and_its_subagents_and_nothing_else() {
    let (_config, main) = shop();
    let found = session(&main, Window::Whole, None).unwrap();
    assert_eq!(found.name, "aaaa1111");
    assert_eq!(
        found.subagents,
        Some(1),
        "neither the .txt nor the link beside it is one"
    );
    assert_eq!(found.date, "2026-12-04", "the latest call, a subagent's");
    let mut codeglance = std::collections::BTreeMap::new();
    codeglance.insert("cli review".to_owned(), 1);
    codeglance.insert("find_symbol".to_owned(), 1);
    assert_eq!(
        found.counts,
        Counts {
            search_followups: Default::default(),
            definition_greps: 0,
            excluded_greps: 0,
            codeglance,
            grep: 1,
            grep_in_bash: 1,
            lsp: 1,
            read_whole: 1,
            read_range: 1,
            hinted_outside: 0,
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
            episodes: Episodes::default(),
            cost: Cost::default(),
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
        session(&outside, Window::Whole, None).is_none(),
        "not under a config's projects/"
    );
    assert!(session(Path::new("/nowhere/a.jsonl"), Window::Whole, None).is_none());
    assert_eq!(
        report(&[outside], Window::Whole, None),
        "no session to count"
    );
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
        report(&[main, empty.clone()], Window::Whole, None),
        "2 sessions and 1 subagent, newest first:\n  \
           aaaa1111  claude  2026-12-04  codeglance 2  grep 2 (bash 1)  lsp 1  read 1 whole, 1 by range\n  \
           bbbb2222  claude  no calls    codeglance 0  grep 0 (bash 0)  lsp 0  read 0 whole, 0 by range\n\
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
        report(&[empty], Window::Whole, None),
        "1 session and 0 subagents, newest first:\n  \
           bbbb2222  claude  no calls    codeglance 0  grep 0 (bash 0)  lsp 0  read 0 whole, 0 by range\n\
         all: codeglance 0  grep 0 (bash 0)  lsp 0  read 0 whole, 0 by range\n\
         turns: main 1 turn (1 transcript), subagent 0 turns (0 transcripts)\n\
         no lookups to compare",
        "a message that only mentions a call dates nothing"
    );
}

#[test]
fn a_line_that_is_not_utf8_is_skipped_and_the_lines_after_it_still_count() {
    let config = Config::new();
    let path = config.sessions().join("ffff6666.jsonl");
    let mut bytes = calls("2026-12-01T00:00:00Z", &[("Grep", json!({}))]).into_bytes();
    bytes.extend(b"\n{\"type\": \"assistant\", \"text\": \"\xff\xfe broken\"}\n");
    bytes.extend(calls("2026-12-02T00:00:00Z", &[("Grep", json!({}))]).into_bytes());
    bytes.push(b'\n');
    fs::write(&path, bytes).unwrap();
    let found = session(&path, Window::Whole, None).unwrap();
    assert_eq!(found.counts.greps(), 2, "the line after the bad one counts");
    assert_eq!(found.date, "2026-12-02");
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
    assert_eq!(
        session(&path, Window::Whole, None).unwrap().date,
        "2026-12-05"
    );
}

#[test]
fn the_command_counts_the_project_it_runs_in() {
    let (config, _) = shop();
    let out = stats_in(&config, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout)
            .starts_with("profile: ~/.claude\n2 sessions and 1 subagent"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!stats_in(&config, &["--sessions", "0"]).status.success());
    let homeless = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("stats")
        .env("PATH", config.bin())
        .env_remove("HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .current_dir(&config.project)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&homeless.stderr);
    assert!(said.contains("or pass --config-dir <dir>"), "{said}");
    assert!(
        !said.contains("--transcript"),
        "stats has no such flag: {said}"
    );
}

/// Sets when `path` was last written to `days` ago.
fn written_days_ago(path: &Path, days: u64) {
    let at = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 3600);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(at)
        .unwrap();
}

/// `codeglance stats` with these arguments, `HOME` the config's.
fn stats_in(config: &Config, args: &[&str]) -> std::process::Output {
    stats_with(config, None, args)
}

/// `stats_in` with `CLAUDE_CONFIG_DIR` set to `variable`.
fn stats_with(config: &Config, variable: Option<&Path>, args: &[&str]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
    command
        .arg("stats")
        .args(args)
        .env("HOME", config.home.path())
        .env("PATH", config.bin())
        .env_remove("CLAUDE_CONFIG_DIR")
        .current_dir(&config.project);
    if let Some(variable) = variable {
        command.env("CLAUDE_CONFIG_DIR", variable);
    }
    command.output().unwrap()
}

fn json_of(out: &std::process::Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// The shop's sessions, a second project's recent one and one last written
/// twenty years ago, and a project folder that is a link out of the config.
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
    written_days_ago(&old, 20 * 365);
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
/// folder that is a link never. The fixtures' entries are of 2026-12, so
/// ten years of window hold them for a while.
#[test]
fn stats_counts_a_config_dir_s_recent_sessions_as_json() {
    let (config, dir, _outside) = two_projects();
    let dir = dir.to_str().unwrap();
    let arm = config
        .home
        .path()
        .join(".cache/codeglance/sessions/aaaa1111-agent-1");
    fs::create_dir_all(&arm).unwrap();
    fs::write(arm.join("orientation-arm"), "none").unwrap();
    let mut week = json_of(&stats_in(
        &config,
        &["--config-dir", dir, "--days", "3650", "--json"],
    ));
    let cache = week.as_object_mut().unwrap().remove("cache").unwrap();
    let mut claude = week.as_object_mut().unwrap().remove("by_agent").unwrap()["claude"].take();
    claude.as_object_mut().unwrap().remove("cache");
    assert_eq!(claude, week, "one agent: its totals are all of them");
    assert_eq!(cache["responses"], 0, "no usage in these transcripts");
    assert_eq!(
        (&cache["cache_write_5m_tokens"], &cache["rebuilds"]),
        (&json!(0), &json!(0)),
        "no usage: none written, not unknown"
    );
    assert_eq!(cache["weighted_input_equivalents"], 0);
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
            "hinted_outside_reach": 0,
            "output_bytes": {"codeglance": 4, "grep": 5, "grep_in_bash": 5, "lsp": 0, "other": 2, "read_whole": 10},
            "other_by_key": {"cargo": {"calls": 1, "bytes": 2}},
            "read_by_ext": {"code": {"calls": 3, "bytes": 10}},
            "turns": {
                "main": {"transcripts": 3, "turns": 5},
                "subagent": {"transcripts": 1, "turns": 1},
            },
            "before_first_edit": {},
            "orientation_arms": {"none": {"subagents": 1, "lookups": 1, "codeglance_calls": 0,
                "read_bytes": 0, "whole_file_reads": 0, "turns": 1}},
        }),
        "the twenty-year-old session is out; the subagent in the arm kept for it"
    );
    let century = json_of(&stats_in(
        &config,
        &["--config-dir", dir, "--days", "36500", "--json"],
    ));
    assert_eq!(century["sessions"], 4);
    assert_eq!(century["grep_calls"], 4);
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
    let text = stats_in(&config, &["--config-dir", dir, "--days", "3650"]);
    assert!(
        String::from_utf8_lossy(&text.stdout)
            .starts_with("profile: ~/.claude (from --config-dir)\n3 sessions and 1 subagent"),
        "without --json, the text report: {}",
        String::from_utf8_lossy(&text.stdout)
    );
    assert!(
        String::from_utf8_lossy(&text.stdout)
            .contains("\n  none  subagents 1  codeglance 0% of 1 lookups"),
        "the arms in the text too"
    );
}

/// Without `--days` the window is a week, by when a transcript was last
/// written and by when each entry was.
#[test]
fn stats_counts_the_latest_week_when_not_told() {
    let config = Config::new();
    let dir = config.home.path().join(".claude");
    let dir = dir.to_str().unwrap();
    let ahead = calls("2099-01-01T00:00:00Z", &[("Grep", json!({}))]);
    let recent = config.write("aaaa0001.jsonl", std::slice::from_ref(&ahead));
    written_days_ago(&recent, 6);
    let stale = config.write("aaaa0002.jsonl", &[ahead]);
    written_days_ago(&stale, 8);
    config.write(
        "aaaa0003.jsonl",
        &[calls("2000-01-01T00:00:00Z", &[("Grep", json!({}))])],
    );
    let week = json_of(&stats_in(&config, &["--config-dir", dir, "--json"]));
    assert_eq!(
        (&week["sessions"], &week["grep_calls"]),
        (&json!(1), &json!(1)),
        "the one written 8 days ago by its file, the one of 2000 by its entry, are out"
    );
    let nine = json_of(&stats_in(
        &config,
        &["--config-dir", dir, "--days", "9", "--json"],
    ));
    assert_eq!(nine["sessions"], 2);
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
/// `--config-dir`, and `--sessions` does not go with `--days`.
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
    refused(
        &["--config-dir", dir, "--sessions", "2", "--days", "2"],
        "cannot be used",
    );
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
    use codeglance::sessions::project::transcripts_since;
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

    let text = report(std::slice::from_ref(&main), Window::Whole, None);
    let json_text = report_json(&[main], Window::Whole, None);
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

#[test]
fn episodes_count_looking_turns_coverage_non_looking_and_prompt_boundaries() {
    let config = Config::new();
    let sonnet = "claude-sonnet-4-6";
    let main = config.write(
        "ffff1111.jsonl",
        &[
            // Episode 1: 3 looking turns (2 covered: edited file + .spec. test, 1 unrelated) then Edit.
            prompt("2026-12-06T10:00:00Z", "fix /secret/prompt_text"),
            model_calls(
                "2026-12-06T10:00:05Z",
                sonnet,
                &[("Read", json!({"file_path": "/secret/src/orders.ts"}))],
            ),
            answers(&[("2026-12-06T10:00:05Z-0", json!("a".repeat(100)))]),
            model_calls(
                "2026-12-06T10:00:10Z",
                sonnet,
                &[("Bash", json!({"command": "cat /secret/src/orders.spec.ts"}))],
            ),
            answers(&[("2026-12-06T10:00:10Z-0", json!("b".repeat(200)))]),
            model_calls(
                "2026-12-06T10:00:15Z",
                sonnet,
                &[
                    ("Read", json!({"file_path": "/secret/src/unrelated.ts"})),
                    ("Glob", json!({"pattern": "*.ts"})),
                ],
            ),
            answers(&[
                ("2026-12-06T10:00:15Z-0", json!("c".repeat(50))),
                ("2026-12-06T10:00:15Z-1", json!("d".repeat(25))),
            ]),
            model_calls(
                "2026-12-06T10:00:25Z",
                sonnet,
                &[("Edit", json!({"file_path": "/secret/src/orders.ts"}))],
            ),
            // Prompt with no edit before the next prompt: must not be counted.
            prompt("2026-12-06T10:01:00Z", "just explain /secret/other.ts"),
            model_calls(
                "2026-12-06T10:01:05Z",
                sonnet,
                &[("Read", json!({"file_path": "/secret/src/other.ts"}))],
            ),
            answers(&[("2026-12-06T10:01:05Z-0", json!("e".repeat(999)))]),
            // Episode 2: 1 looking turn, then a mixed Read + WebFetch turn ends the run, then Write.
            prompt("2026-12-06T10:02:00Z", "update orders"),
            model_calls("2026-12-06T10:02:05Z", sonnet, &[("Grep", json!({}))]),
            answers(&[("2026-12-06T10:02:05Z-0", json!("f".repeat(40)))]),
            model_calls(
                "2026-12-06T10:02:10Z",
                sonnet,
                &[
                    ("Read", json!({"file_path": "/secret/src/orders.ts"})),
                    ("WebFetch", json!({"url": "https://secret.example/doc"})),
                ],
            ),
            answers(&[
                ("2026-12-06T10:02:10Z-0", json!("g".repeat(500))),
                ("2026-12-06T10:02:10Z-1", json!("h".repeat(499))),
            ]),
            // Lookup after the run ended does not increment T_pre.
            model_calls(
                "2026-12-06T10:02:15Z",
                sonnet,
                &[("Read", json!({"file_path": "/secret/src/orders.ts"}))],
            ),
            model_calls(
                "2026-12-06T10:02:35Z",
                sonnet,
                &[("Write", json!({"file_path": "/secret/src/orders.ts"}))],
            ),
        ],
    );

    let text = report(std::slice::from_ref(&main), Window::Whole, None);
    let json_text = report_json(&[main], Window::Whole, None);
    let parsed: Value = serde_json::from_str(&json_text).unwrap();

    for leaked in [
        "/secret/",
        "prompt_text",
        "orders.ts",
        "orders.spec.ts",
        "unrelated.ts",
        "secret.example",
    ] {
        assert!(!text.contains(leaked), "text leaked {leaked}: {text}");
        assert!(
            !json_text.contains(leaked),
            "json leaked {leaked}: {json_text}"
        );
    }

    assert!(text.contains("Before the first edit:"));
    assert!(
        text.contains(
            "  claude-sonnet-4-6  main  2 episodes  T_pre med 2 p90 3  removable med 0.5  30s med  415 B"
        ),
        "unexpected report:\n{text}"
    );
    assert_eq!(
        parsed["before_first_edit"],
        json!({
            "claude-sonnet-4-6": {
                "main": {
                    "episodes": 2,
                    "t_pre_median": 2.0,
                    "t_pre_p90": 3,
                    "t_removable_median": 0.5,
                    "seconds_median": 30.0,
                    "looking_bytes": 415,
                }
            }
        })
    );
}

#[test]
fn episodes_split_by_model_and_subagent_and_compute_odd_and_even_medians() {
    let config = Config::new();
    let opus = "claude-opus-4-6";
    let haiku = "claude-haiku-4-5";
    let main = config.write(
        "ffff2222.jsonl",
        &[
            // Opus main ep 1: T_pre 0, 5s.
            prompt("2026-12-06T11:00:00Z", "quick edit"),
            model_calls(
                "2026-12-06T11:00:05Z",
                opus,
                &[("Edit", json!({"file_path": "src/a.rs"}))],
            ),
            // Opus main ep 2: T_pre 2 (sed + head of tests/ file -> 2 covered -> T_removable 1), 15s, 60 B.
            prompt("2026-12-06T11:01:00Z", "check and edit"),
            model_calls(
                "2026-12-06T11:01:03Z",
                opus,
                &[("Bash", json!({"command": "sed -n '1,10p' src/a.rs"}))],
            ),
            answers(&[("2026-12-06T11:01:03Z-0", json!("x".repeat(30)))]),
            model_calls(
                "2026-12-06T11:01:06Z",
                opus,
                &[(
                    "Bash",
                    json!({"command": "head -n 5 tests/a_integration.rs"}),
                )],
            ),
            answers(&[("2026-12-06T11:01:06Z-0", json!("y".repeat(30)))]),
            model_calls(
                "2026-12-06T11:01:15Z",
                opus,
                &[("Edit", json!({"file_path": "src/a.rs"}))],
            ),
            // Opus main ep 3: T_pre 4 (mcp codeglance, LSP, ls, rg), 0 covered, 50s, 40 B.
            prompt("2026-12-06T11:02:00Z", "explore then notebook"),
            model_calls(
                "2026-12-06T11:02:05Z",
                opus,
                &[("mcp__codeglance__map_file", json!({}))],
            ),
            answers(&[("2026-12-06T11:02:05Z-0", json!("1".repeat(10)))]),
            model_calls("2026-12-06T11:02:10Z", opus, &[("LSP", json!({}))]),
            answers(&[("2026-12-06T11:02:10Z-0", json!("2".repeat(10)))]),
            model_calls(
                "2026-12-06T11:02:15Z",
                opus,
                &[("Bash", json!({"command": "ls src"}))],
            ),
            answers(&[("2026-12-06T11:02:15Z-0", json!("3".repeat(10)))]),
            model_calls(
                "2026-12-06T11:02:20Z",
                opus,
                &[("Bash", json!({"command": "rg foo src"}))],
            ),
            answers(&[("2026-12-06T11:02:20Z-0", json!("4".repeat(10)))]),
            model_calls(
                "2026-12-06T11:02:50Z",
                opus,
                &[("NotebookEdit", json!({"notebook_path": "nb.ipynb"}))],
            ),
            // Haiku main ep 1: T_pre 1, 1 covered -> T_removable 0, 10s, 20 B.
            prompt("2026-12-06T11:03:00Z", "haiku edit"),
            model_calls(
                "2026-12-06T11:03:04Z",
                haiku,
                &[("Read", json!({"file_path": "src/b.rs"}))],
            ),
            answers(&[("2026-12-06T11:03:04Z-0", json!("z".repeat(20)))]),
            model_calls(
                "2026-12-06T11:03:10Z",
                haiku,
                &[("MultiEdit", json!({"file_path": "src/b.rs"}))],
            ),
        ],
    );
    config.write(
        "ffff2222/subagents/sub-1.jsonl",
        &[
            // Opus subagent ep 1: T_pre 1, 1 covered -> T_removable 0, 10s, 30 B.
            prompt("2026-12-06T11:04:00Z", "subtask 1"),
            model_calls(
                "2026-12-06T11:04:04Z",
                opus,
                &[("Read", json!({"file_path": "src/c.rs"}))],
            ),
            answers(&[("2026-12-06T11:04:04Z-0", json!("s".repeat(30)))]),
            model_calls(
                "2026-12-06T11:04:10Z",
                opus,
                &[("Edit", json!({"file_path": "src/c.rs"}))],
            ),
            // Opus subagent ep 2: T_pre 2, 2 covered (_test.) -> T_removable 1, 20s, 70 B.
            prompt("2026-12-06T11:05:00Z", "subtask 2"),
            model_calls(
                "2026-12-06T11:05:05Z",
                opus,
                &[("Read", json!({"file_path": "src/c.rs"}))],
            ),
            answers(&[("2026-12-06T11:05:05Z-0", json!("t".repeat(35)))]),
            model_calls(
                "2026-12-06T11:05:10Z",
                opus,
                &[("Read", json!({"file_path": "src/c_test.rs"}))],
            ),
            answers(&[("2026-12-06T11:05:10Z-0", json!("u".repeat(35)))]),
            model_calls(
                "2026-12-06T11:05:20Z",
                opus,
                &[("Edit", json!({"file_path": "src/c.rs"}))],
            ),
        ],
    );

    let text = report(std::slice::from_ref(&main), Window::Whole, None);
    let parsed: Value = serde_json::from_str(&report_json(&[main], Window::Whole, None)).unwrap();

    assert_eq!(
        parsed["before_first_edit"],
        json!({
            "claude-haiku-4-5": {
                "main": {
                    "episodes": 1,
                    "t_pre_median": 1.0,
                    "t_pre_p90": 1,
                    "t_removable_median": 0.0,
                    "seconds_median": 10.0,
                    "looking_bytes": 20,
                }
            },
            "claude-opus-4-6": {
                "main": {
                    "episodes": 3,
                    "t_pre_median": 2.0,
                    "t_pre_p90": 4,
                    "t_removable_median": 0.0,
                    "seconds_median": 15.0,
                    "looking_bytes": 100,
                },
                "subagent": {
                    "episodes": 2,
                    "t_pre_median": 1.5,
                    "t_pre_p90": 2,
                    "t_removable_median": 0.5,
                    "seconds_median": 15.0,
                    "looking_bytes": 100,
                }
            }
        })
    );

    let block: Vec<&str> = text
        .lines()
        .skip_while(|line| *line != "Before the first edit:")
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .collect();
    assert_eq!(
        block,
        [
            "  claude-haiku-4-5  main  1 episode  T_pre med 1 p90 1  removable med 0  10s med  20 B",
            "  claude-opus-4-6  main  3 episodes  T_pre med 2 p90 4  removable med 0  15s med  100 B",
            "  claude-opus-4-6  subagent  2 episodes  T_pre med 1.5 p90 2  removable med 0.5  15s med  100 B",
        ]
    );
}

#[test]
fn a_shell_read_counts_as_a_read_and_a_recall_under_development_not_at_all() {
    let config = Config::new();
    let own = tempfile::tempdir().unwrap();
    fs::write(
        own.path().join("Cargo.toml"),
        "[package]\nname = \"codeglance\"\n",
    )
    .unwrap();
    let at = "2026-12-05T10:00:00Z";
    let in_own_tree = |line: String| {
        let mut event: Value = serde_json::from_str(&line).unwrap();
        event["cwd"] = json!(own.path());
        event.to_string()
    };
    let main = config.write(
        "ffff2222.jsonl",
        &[
            calls(
                at,
                &[
                    ("Bash", json!({"command": "cat src/a.rs"})),
                    ("Bash", json!({"command": "sed -n 1,9p src/b.ts"})),
                    ("Bash", json!({"command": "cat notes.md 2>/dev/null"})),
                    ("Bash", json!({"command": "cat src/a.rs | grep fn"})),
                    (
                        "Bash",
                        json!({"command": "codeglance recall --transcript t.jsonl x"}),
                    ),
                    ("Bash", json!({"command": "codeglance recall orders"})),
                ],
            ),
            answers(&[
                (&format!("{at}-0"), json!("a".repeat(40))),
                (&format!("{at}-1"), json!("b".repeat(20))),
                (&format!("{at}-2"), json!("m".repeat(10))),
                (&format!("{at}-3"), json!("c".repeat(5))),
                (&format!("{at}-4"), json!("r".repeat(1000))),
                (&format!("{at}-5"), json!("s".repeat(7))),
            ]),
            in_own_tree(calls(
                "2026-12-05T10:01:00Z",
                &[("Bash", json!({"command": "codeglance recall orders"}))],
            )),
        ],
    );
    let parsed: Value = serde_json::from_str(&report_json(&[main], Window::Whole, None)).unwrap();
    assert_eq!(parsed["whole_file_reads"], 2, "{parsed}");
    assert_eq!(parsed["ranged_reads"], 1, "{parsed}");
    assert_eq!(
        parsed["read_by_ext"],
        json!({
            "code": {"calls": 2, "bytes": 60},
            "md": {"calls": 1, "bytes": 10},
        })
    );
    assert_eq!(
        parsed["other_by_key"],
        json!({"cat": {"calls": 1, "bytes": 5}})
    );
    assert_eq!(parsed["codeglance_by_tool"], json!({"cli recall": 1}));
    assert_eq!(parsed["output_bytes"]["codeglance"], 7);
}

/// An assistant line of a transcript carrying the usage of one response.
fn billed(id: &str, split: Option<(u64, u64)>, written: u64, read: u64) -> String {
    let mut usage = json!({
        "input_tokens": 3,
        "cache_creation_input_tokens": written,
        "cache_read_input_tokens": read,
        "output_tokens": 4
    });
    if let Some((five, hour)) = split {
        usage["cache_creation"] =
            json!({"ephemeral_5m_input_tokens": five, "ephemeral_1h_input_tokens": hour});
    }
    json!({"type": "assistant", "timestamp": "2026-12-06T10:00:00Z",
        "message": {"id": id, "content": [{"type": "text", "text": "secret words"}], "usage": usage}})
    .to_string()
}

fn cache_session() -> (Config, PathBuf) {
    let config = Config::new();
    let main = config.write(
        "ffff1111.jsonl",
        &[
            billed("m1", Some((20_000, 0)), 20_000, 0),
            billed("m1", Some((20_000, 0)), 20_000, 0),
            billed("m2", Some((0, 0)), 0, 20_000),
            billed("m3", Some((9_999, 0)), 9_999, 0),
            billed("m4", Some((0, 30_000)), 30_000, 0),
            billed("m5", None, 25_000, 40_000),
            billed("m6", None, 25_000, 0),
        ],
    );
    config.write(
        "ffff1111/subagents/sub-1.jsonl",
        &[
            billed("s1", Some((12_000, 0)), 12_000, 0),
            billed("s2", Some((12_000, 0)), 12_000, 0),
        ],
    );
    (config, main)
}

#[test]
fn the_text_report_shows_what_the_cache_cost_and_where_it_was_rebuilt() {
    let (_config, main) = cache_session();
    let text = report(std::slice::from_ref(&main), Window::Whole, None);
    // Six responses once each, a subagent's two; main rebuilds: m4 (#4 as
    // the 4th response) and m6 (#6); the subagent has one rebuild, unnumbered.
    let session_line = text.lines().find(|l| l.starts_with("  ")).unwrap();
    assert!(
        session_line.contains("rebuilds 3 (changed 3: #4 unknown, #6 unknown)"),
        "{session_line}"
    );
    let all_line = text.lines().find(|l| l.starts_with("all:")).unwrap();
    assert!(
        all_line.contains("cost ") && all_line.ends_with("rebuilds 3 (changed 3: unknown 3)"),
        "a total has causes, no response numbers: {all_line}"
    );
    assert!(!text.contains("secret words"));
}

#[test]
fn a_session_without_usage_has_no_cost_text() {
    let config = Config::new();
    let main = config.write(
        "gggg1111.jsonl",
        &[calls("2026-12-06T10:00:00Z", &[("Grep", json!({}))])],
    );
    let text = report(&[main], Window::Whole, None);
    assert!(!text.contains("cost "), "{text}");
    assert!(!text.contains("rebuilds"), "{text}");
}

#[test]
fn the_json_carries_the_cache_cost_in_total_and_by_session() {
    let (_config, main) = cache_session();
    let parsed: Value = serde_json::from_str(&report_json(&[main], Window::Whole, None)).unwrap();
    let cache = &parsed["cache"];
    // m1 counted once (20k), the unsplit m5/m6 count as 5m, subagent 24k.
    assert_eq!(cache["responses"], 8);
    assert_eq!(cache["input_tokens"], 24);
    assert_eq!(cache["output_tokens"], 32);
    assert_eq!(
        cache["cache_write_5m_tokens"],
        20_000 + 9_999 + 25_000 * 2 + 24_000
    );
    assert_eq!(cache["cache_write_1h_tokens"], 30_000);
    assert_eq!(cache["cache_read_tokens"], 60_000);
    assert_eq!(cache["rebuilds"], 3);
    let weighted: f64 = 24.0 + 32.0 * 5.0 + 103_999.0 * 1.25 + 30_000.0 * 2.0 + 6_000.0;
    assert_eq!(cache["weighted_input_equivalents"], weighted.round() as u64);
    assert_eq!(cache["sessions"][0]["rebuilds"], 3);
    assert_eq!(cache["sessions"][0]["changed_at"], json!([4, 6]));
    assert_eq!(
        (
            &cache["rebuilds_expired"],
            &cache["rebuilds_compacted"],
            &cache["rebuilds_changed"]
        ),
        (&json!(0), &json!(0), &json!(3))
    );
}

#[test]
fn rebuilds_are_told_by_cause_and_a_zero_cause_is_left_out() {
    let config = Config::new();
    let at = |id: &str, time: &str| {
        let mut line: Value =
            serde_json::from_str(&billed(id, Some((20_000, 0)), 20_000, 0)).unwrap();
        line["timestamp"] = json!(time);
        line.to_string()
    };
    let compact = json!({"type": "user", "isCompactSummary": true,
        "message": {"content": "secret summary"}})
    .to_string();
    let main = config.write(
        "hhhh1111.jsonl",
        &[
            at("a", "2026-12-10T08:00:00Z"),
            at("b", "2026-12-10T08:20:00Z"),
            compact,
            at("c", "2026-12-10T08:20:05Z"),
        ],
    );
    let text = report(std::slice::from_ref(&main), Window::Whole, None);
    assert!(
        text.contains("rebuilds 2 (expired 1, compacted 1)"),
        "{text}"
    );
    assert!(!text.contains("changed"), "{text}");
    assert!(!text.contains("secret summary"));
    let parsed: Value = serde_json::from_str(&report_json(&[main], Window::Whole, None)).unwrap();
    assert_eq!(parsed["cache"]["rebuilds_expired"], 1);
    assert_eq!(parsed["cache"]["rebuilds_compacted"], 1);
    assert_eq!(parsed["cache"]["sessions"][0]["changed_at"], json!([]));
}

#[test]
fn a_changed_rebuild_is_named_by_what_came_before_it() {
    let config = Config::new();
    let at = |id: &str, model: &str, written: u64, read: u64| {
        let mut line: Value =
            serde_json::from_str(&billed(id, Some((0, written)), written, read)).unwrap();
        line["message"]["model"] = json!(model);
        line.to_string()
    };
    let attachment = |kind: &str| {
        json!({"type": "attachment", "timestamp": "2026-12-06T10:00:00Z",
            "attachment": {"type": kind, "content": "secret context"}})
        .to_string()
    };
    let main = config.write(
        "iiii1111.jsonl",
        &[
            at("a", "opus", 20_000, 0),
            attachment("deferred_tools_record"),
            at("b", "opus", 20_000, 0),
            attachment("hook_additional_context"),
            at("c", "opus", 20_000, 0),
            at("d", "fable", 20_000, 0),
        ],
    );
    let parsed: Value = serde_json::from_str(&report_json(
        std::slice::from_ref(&main),
        Window::Whole,
        None,
    ))
    .unwrap();
    let session = &parsed["cache"]["sessions"][0];
    assert_eq!(session["changed_at"], json!([2, 3, 4]));
    assert_eq!(
        session["changed_causes"],
        json!(["tools_loaded", "unknown", "model_switch"])
    );
    let by_cause = json!({"model_switch": 1, "tools_loaded": 1, "unknown": 1});
    assert_eq!(session["rebuilds_changed_by_cause"], by_cause);
    assert_eq!(parsed["cache"]["rebuilds_changed_by_cause"], by_cause);
    let text = report(std::slice::from_ref(&main), Window::Whole, None);
    assert!(
        text.contains("(changed 3: #2 tools_loaded, #3 unknown, #4 model_switch)"),
        "{text}"
    );
    assert!(
        text.contains("(changed 3: model_switch 1, tools_loaded 1, unknown 1)"),
        "{text}"
    );
    assert!(!text.contains("secret"), "{text}");
}

/// 2026-12-12T00:00:00Z, the start of the window the tests below count in.
const DEC_12: i64 = 1_797_033_600;

/// An assistant line at `at` making `tools` calls and writing `written`
/// tokens into the 5-minute cache.
fn billed_calls(at: &str, id: &str, written: u64, tools: &[(&str, Value)]) -> String {
    let mut line: Value = serde_json::from_str(&calls(at, tools)).unwrap();
    line["message"]["id"] = json!(id);
    line["message"]["usage"] = json!({
        "input_tokens": 1,
        "cache_creation_input_tokens": written,
        "cache_creation": {"ephemeral_5m_input_tokens": written, "ephemeral_1h_input_tokens": 0},
        "cache_read_input_tokens": 0,
        "output_tokens": 1
    });
    line.to_string()
}

/// A session started on 12-09 and resumed on 12-12: a cold start and an
/// expired rebuild before the window, one more inside it; a Grep and an
/// LSP call before, the LSP answered only inside; a Grep inside.
fn resumed(config: &Config) -> PathBuf {
    config.write(
        "kkkk1111.jsonl",
        &[
            prompt("2026-12-09T10:00:00Z", "start"),
            billed_calls(
                "2026-12-09T10:00:01Z",
                "r1",
                20_000,
                &[("Grep", json!({})), ("LSP", json!({}))],
            ),
            answers(&[("2026-12-09T10:00:01Z-0", json!("early"))]),
            billed_calls("2026-12-09T12:00:00Z", "r2", 20_000, &[]),
            prompt("2026-12-12T09:00:00Z", "resume"),
            billed_calls("2026-12-12T09:00:01Z", "r3", 20_000, &[("Grep", json!({}))]),
            answers(&[
                ("2026-12-12T09:00:01Z-0", json!("abc")),
                ("2026-12-09T10:00:01Z-1", json!("late answer")),
            ]),
        ],
    )
}

#[test]
fn a_window_counts_only_the_entries_written_in_it_cost_and_rebuilds_included() {
    let config = Config::new();
    let main = resumed(&config);
    let found = session(&main, Window::Since(DEC_12), None).unwrap();
    assert_eq!(found.date, "2026-12-12");
    assert_eq!(found.counted_from.as_deref(), Some("12-12"));
    assert_eq!((found.counts.grep, found.counts.lsp), (1, 0));
    assert_eq!(
        found.counts.output,
        [("grep", 3), ("lsp", 11)].into(),
        "an answer counts by its own time, under the kind of a call made before"
    );
    assert_eq!(found.counts.cost.responses, 1);
    assert_eq!(found.counts.cost.write_5m, 20_000);
    assert_eq!(
        found.counts.cost.rebuilds.expired, 1,
        "the clock ran on through the entries before: no second cold start"
    );
    assert_eq!(found.counts.breakdown.main.turns, 1);

    let whole = session(&main, Window::Whole, None).unwrap();
    assert_eq!(whole.counted_from, None, "--sessions counts it whole");
    assert_eq!((whole.counts.grep, whole.counts.lsp), (2, 1));
    assert_eq!(whole.counts.cost.responses, 3);
    assert_eq!(whole.counts.cost.rebuilds.expired, 2);
    assert_eq!(whole.counts.breakdown.main.turns, 3);

    let text = report(std::slice::from_ref(&main), Window::Since(DEC_12), None);
    assert!(
        text.contains("  kkkk1111  claude  2026-12-12 (counted from 12-12)  codeglance 0  grep 1"),
        "{text}"
    );
    assert!(
        !report(std::slice::from_ref(&main), Window::Whole, None).contains("counted from"),
        "a session counted whole says nothing"
    );
    let parsed: Value =
        serde_json::from_str(&report_json(&[main], Window::Since(DEC_12), None)).unwrap();
    assert_eq!(parsed["grep_calls"], 1);
    assert_eq!(parsed["lsp_calls"], 0);
    assert_eq!(parsed["output_bytes"], json!({"grep": 3, "lsp": 11}));
    assert_eq!(parsed["cache"]["responses"], 1);
    assert_eq!(parsed["cache"]["rebuilds_expired"], 1);
    assert_eq!(parsed["cache"]["sessions"][0]["counted_from"], "12-12");
    assert_eq!(
        parsed["turns"]["main"],
        json!({"transcripts": 1, "turns": 1})
    );
}

#[test]
fn a_session_entirely_in_the_window_is_counted_whole_and_says_nothing() {
    let (_config, main) = shop();
    let since = DEC_12 - 30 * 24 * 3600;
    let windowed = session(&main, Window::Since(since), None).unwrap();
    assert_eq!(windowed, session(&main, Window::Whole, None).unwrap());
    let parsed: Value =
        serde_json::from_str(&report_json(&[main], Window::Since(since), None)).unwrap();
    assert_eq!(parsed["cache"]["sessions"][0]["counted_from"], Value::Null);
}

#[test]
fn a_session_with_nothing_in_the_window_is_left_out_though_written_since() {
    let (config, main) = shop();
    assert!(
        session(&main, Window::Since(DEC_12), None).is_none(),
        "written now, its entries and its subagent's all before 12-12"
    );
    assert_eq!(
        report(std::slice::from_ref(&main), Window::Since(DEC_12), None),
        "no session to count"
    );
    let parsed: Value = serde_json::from_str(&report_json(
        std::slice::from_ref(&main),
        Window::Since(DEC_12),
        None,
    ))
    .unwrap();
    assert_eq!(parsed["sessions"], 0);
    assert_eq!(parsed["subagents"], 0);

    config.write(
        "aaaa1111/subagents/agent-2.jsonl",
        &[calls("2026-12-13T00:00:00Z", &[("Grep", json!({}))])],
    );
    let found = session(&main, Window::Since(DEC_12), None).unwrap();
    assert_eq!(
        (found.subagents, found.counts.grep),
        (Some(1), 1),
        "only the subagent with entries in the window counts"
    );
    assert_eq!(found.counts.breakdown.main.transcripts, 0);
    assert_eq!(found.counts.breakdown.subagent.transcripts, 1);
    assert_eq!(found.counted_from, None);
}

#[test]
fn a_subagent_last_written_before_the_window_is_not_read() {
    let (config, main) = shop();
    let stale = config.write(
        "aaaa1111/subagents/agent-2.jsonl",
        &[calls("2026-12-13T00:00:00Z", &[("Grep", json!({}))])],
    );
    written_days_ago(&stale, 20 * 365);
    assert!(
        session(&main, Window::Since(DEC_12), None).is_none(),
        "its file says it holds nothing since 12-12, so its lines are not looked at"
    );
    assert_eq!(
        session(&main, Window::Whole, None).unwrap().subagents,
        Some(2),
        "counted whole, every subagent is read"
    );
}

/// `--days` through the command: the session line says where it was cut.
#[test]
fn stats_days_counts_a_resumed_session_from_the_window() {
    let config = Config::new();
    let dir = config.home.path().join(".claude");
    config.write(
        "llll1111.jsonl",
        &[
            calls("2000-01-01T00:00:00Z", &[("Grep", json!({}))]),
            calls("2099-01-01T00:00:00Z", &[("LSP", json!({}))]),
        ],
    );
    let out = stats_in(
        &config,
        &["--config-dir", dir.to_str().unwrap(), "--days", "3"],
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(
            "  llll1111  claude  2099-01-01 (counted from 01-01)  codeglance 0  grep 0 (bash 0)  lsp 1"
        ),
        "{text}"
    );
    let parsed = json_of(&stats_in(
        &config,
        &[
            "--config-dir",
            dir.to_str().unwrap(),
            "--days",
            "3",
            "--json",
        ],
    ));
    assert_eq!(
        (&parsed["grep_calls"], &parsed["lsp_calls"]),
        (&json!(0), &json!(1))
    );
}

#[test]
fn a_session_resumed_without_a_call_in_the_window_has_no_calls_to_date_it() {
    let config = Config::new();
    let main = config.write(
        "mmmm1111.jsonl",
        &[
            calls("2026-12-09T10:00:00Z", &[("Grep", json!({}))]),
            prompt("2026-12-13T10:00:00Z", "anything new?"),
        ],
    );
    let found = session(&main, Window::Since(DEC_12), None).unwrap();
    assert_eq!(found.date, "", "the call of 12-09 is outside");
    assert_eq!(found.counts.greps(), 0);
    assert_eq!(found.counted_from.as_deref(), Some("12-13"));
}

/// A home with a session of the project in `~/.claude` (a grep) and two in
/// `~/.claude-work` (an LSP call each), and envai's stand-in answering
/// `status --json` with the work profile only when run in the project.
fn two_profiles() -> (Config, PathBuf) {
    let config = Config::new();
    config.write(
        "pppp0001.jsonl",
        &[calls("2026-12-01T00:00:00Z", &[("Grep", json!({}))])],
    );
    let work = config.sessions_in(".claude-work");
    for name in ["wwww0001", "wwww0002"] {
        fs::write(
            work.join(format!("{name}.jsonl")),
            calls("2026-12-14T00:00:00Z", &[("LSP", json!({}))]),
        )
        .unwrap();
    }
    let work = config.home.path().join(".claude-work");
    config.envai(&format!(
        r#"[ "$1 $2" = "status --json" ] && [ "$(pwd -P)" = "{}" ] || exit 1
printf '{{"profile": "%s", "root": "/x"}}' "{}""#,
        config.project.display(),
        work.display()
    ));
    (config, work)
}

fn stdout_of(out: &std::process::Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn stats_reads_the_profile_envai_starts_in_the_folder_and_says_so() {
    let (config, _) = two_profiles();
    let text = stdout_of(&stats_in(&config, &[]));
    assert!(
        text.starts_with("profile: ~/.claude-work (from envai)\n2 sessions and 0 subagents"),
        "{text}"
    );
    assert!(text.contains("lsp 2"), "{text}");
}

#[test]
fn envai_is_asked_about_the_folder_repo_names() {
    let (config, _) = two_profiles();
    let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["--repo", config.project.to_str().unwrap(), "stats"])
        .env("HOME", config.home.path())
        .env("PATH", config.bin())
        .env_remove("CLAUDE_CONFIG_DIR")
        .current_dir(config.home.path())
        .output()
        .unwrap();
    let text = stdout_of(&out);
    assert!(
        text.starts_with("profile: ~/.claude-work (from envai)\n"),
        "{text}"
    );
}

#[test]
fn the_variable_wins_over_envai_and_the_option_over_both() {
    let (config, work) = two_profiles();
    let default = config.home.path().join(".claude");
    let text = stdout_of(&stats_with(&config, Some(&default), &[]));
    assert!(
        text.starts_with("profile: ~/.claude (from CLAUDE_CONFIG_DIR)\n1 session and 0 subagents"),
        "{text}"
    );
    let text = stdout_of(&stats_with(
        &config,
        Some(&default),
        &["--config-dir", work.to_str().unwrap(), "--sessions", "1"],
    ));
    assert!(
        text.starts_with("profile: ~/.claude-work (from --config-dir)\n1 session and 0 subagents"),
        "--config-dir goes with --sessions, the project's latest there: {text}"
    );
}

#[test]
fn envai_failing_slow_or_naming_no_folder_leaves_the_default() {
    let (config, _) = two_profiles();
    let defaulted = |why: &str| {
        let text = stdout_of(&stats_in(&config, &[]));
        assert!(
            text.starts_with("profile: ~/.claude\n1 session and 0 subagents"),
            "{why}: {text}"
        );
    };
    config.envai("exit 1");
    defaulted("failing");
    config.envai(r#"printf '{"profile": "/no/such/folder"}'"#);
    defaulted("naming a folder that is not there");
    config.envai("printf 'profile: work'");
    defaulted("not JSON");
    config.envai("exec /bin/sleep 5");
    let started = std::time::Instant::now();
    defaulted("slow");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(4),
        "envai is waited for a second, not to its end"
    );
    fs::remove_file(config.bin().join("envai")).unwrap();
    defaulted("not installed");
}

#[test]
fn json_stays_one_object_and_the_profile_goes_to_stderr() {
    let (config, _) = two_profiles();
    let out = stats_in(&config, &["--json"]);
    assert_eq!(json_of(&out)["lsp_calls"], 2);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "profile: ~/.claude-work (from envai)\n"
    );
}

#[test]
fn a_profile_without_this_folder_s_sessions_names_another_that_has_them() {
    let (config, _) = two_profiles();
    config.envai("exit 1");
    fs::remove_dir_all(config.sessions()).unwrap();
    let out = stats_in(&config, &[]);
    assert!(!out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "profile: ~/.claude\n",
        "named before it fails"
    );
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("no Claude Code sessions for"), "{said}");
    assert!(
        said.ends_with(
            "\n~/.claude-work has sessions of this folder: \
             codeglance stats --config-dir ~/.claude-work --sessions 10\n"
        ),
        "{said}"
    );
    let said =
        String::from_utf8_lossy(&stats_in(&config, &["--sessions", "3"]).stderr).into_owned();
    assert!(said.contains("--sessions 3\n"), "the count asked: {said}");

    fs::remove_dir_all(config.sessions_in(".claude-work")).unwrap();
    let said = String::from_utf8_lossy(&stats_in(&config, &[]).stderr).into_owned();
    assert!(
        !said.contains("has sessions of this folder"),
        "no other profile has any: {said}"
    );
}

#[test]
fn adoption_separates_coordination_and_withholds_uncertain_shares() {
    let config = Config::new();
    let path = config.write(
        "ad0f7100.jsonl",
        &[calls(
            "2026-12-01T10:00:00Z",
            &[
                (
                    "Bash",
                    json!({"command":"codeglance --repo find uses Cart"}),
                ),
                ("Bash", json!({"command":"codeglance claim src/cart.rs"})),
                ("mcp__codeglance__find_symbol", json!({"name":"Cart"})),
                ("Grep", json!({"pattern":"class Cart"})),
                ("Bash", json!({"command":"rg 'fn total' src"})),
                ("Grep", json!({"pattern":"Cart"})),
            ],
        )],
    );
    let mut s = session(&path, Window::Whole, None).unwrap();
    let summary =
        |s: &codeglance::stats::Session| codeglance::stats::adoption(std::slice::from_ref(s));
    let a = summary(&s);
    assert_eq!(a["codeglance"]["coordination"], 1);
    assert_eq!(a["codeglance"]["uses"], 1);
    assert_eq!(a["definition_greps"], 2);
    assert_eq!(a["ambiguous_greps"], 1);
    assert!(a["definition_share"].is_null());
    assert_eq!(a["ambiguous_fraction"], 1.0 / 3.0);
    s.counts.grep -= 1;
    assert_eq!(summary(&s)["definition_share"], 1.0 / 3.0);
    s.counts.grep += 1;
    assert!(summary(&s)["definition_share"].is_null());
    assert!(codeglance::stats::adoption(&[])["definition_share"].is_null());
}

#[test]
fn search_followups_require_a_returned_search_and_stop_at_a_new_prompt() {
    let config = Config::new();
    let at = |n: u8| format!("2026-12-01T10:00:{n:02}Z");
    let answer = |n| {
        let mut event: Value = serde_json::from_str(&answers(&[(
            &format!("{}-0", at(n)),
            json!("private output"),
        )]))
        .unwrap();
        event["timestamp"] = json!(at(n + 1));
        event.to_string()
    };
    let search = ("Bash", json!({"command":"codeglance search private_query"}));
    let path = config.write(
        "ad0f7101.jsonl",
        &[
            calls(&at(0), std::slice::from_ref(&search)),
            answer(0),
            calls(&at(2), &[("mcp__codeglance__search_code", json!({}))]),
            answer(2),
            calls(&at(4), &[("Read", json!({"file_path":"secret.rs"}))]),
            answer(4),
            calls(&at(6), std::slice::from_ref(&search)),
            answer(6),
            prompt(&at(8), "another task"),
            calls(&at(9), &[search]),
            answer(9),
            calls(&at(11), &[("Grep", json!({}))]),
        ],
    );
    let s = session(&path, Window::Whole, None).unwrap();
    let report = codeglance::stats::adoption(&[s]);
    assert_eq!(
        report["search_followups"],
        json!({
            "search_again":1, "read_or_navigate":1, "grep_or_lsp":1, "other":0
        })
    );
    assert!(!report.to_string().contains("private"));
    assert!(!report.to_string().contains("secret.rs"));
}
