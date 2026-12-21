//! `codeglance stats` over Codex's rollouts, alone and beside Claude Code's
//! transcripts. The rollouts are built from the record shapes Codex writes,
//! with made-up content.

use codeglance::stats::{
    Window, codex_sessions, newest_first, report_json_of, report_of, sessions,
};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ID: &str = "01a00000-0000-7000-8000-00000000c0de";
const OTHER_ID: &str = "02b00000-0000-7000-8000-0000000007e5";

fn meta(id: &str, cwd: &Path, at: &str) -> String {
    json!({
        "timestamp": at, "type": "session_meta",
        "payload": {"id": id, "cwd": cwd, "originator": "codex_exec", "base_instructions": {"text": "be kind"}}
    })
    .to_string()
}

/// A response item.
fn item(at: &str, payload: Value) -> String {
    json!({"timestamp": at, "type": "response_item", "payload": payload}).to_string()
}

fn function_call(at: &str, id: &str, name: &str, arguments: Value) -> String {
    item(
        at,
        json!({"type": "function_call", "call_id": id, "name": name, "arguments": arguments.to_string()}),
    )
}

fn output(at: &str, id: &str, text: &str) -> String {
    item(
        at,
        json!({"type": "function_call_output", "call_id": id, "output": text}),
    )
}

/// An item a code-mode script's call completed.
fn completed(at: &str, item: Value) -> String {
    json!({"timestamp": at, "type": "event_msg", "payload": {"type": "item_completed", "item": item}})
        .to_string()
}

fn token_count(at: &str, input: u64, cached: u64, out: u64, total: u64) -> String {
    json!({
        "timestamp": at, "type": "event_msg",
        "payload": {"type": "token_count", "info": {
            "last_token_usage": {"input_tokens": input, "cached_input_tokens": cached, "output_tokens": out},
            "total_token_usage": {"total_tokens": total}
        }}
    })
    .to_string()
}

struct Home {
    home: tempfile::TempDir,
    project: PathBuf,
}

impl Home {
    fn new() -> Home {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().canonicalize().unwrap().join("work/shop");
        fs::create_dir_all(&project).unwrap();
        Home { home, project }
    }

    fn codex(&self) -> PathBuf {
        self.home.path().join(".codex")
    }

    /// A rollout in Codex's day folder `day` (`2026/12/01`).
    fn rollout(&self, day: &str, name: &str, lines: &[String]) -> PathBuf {
        let folder = self.codex().join("sessions").join(day);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("rollout-{name}.jsonl"));
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    /// A Claude Code transcript of the project, with one grep.
    fn claude(&self, name: &str, at: &str) -> PathBuf {
        let slug: String = self
            .project
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let folder = self.home.path().join(".claude/projects").join(slug);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{name}.jsonl"));
        let line = json!({"type": "assistant", "timestamp": at, "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": "Grep", "input": {}}
        ]}});
        fs::write(&path, format!("{line}\n")).unwrap();
        path
    }

    fn stats(&self, args: &[&str]) -> std::process::Output {
        self.stats_with(None, args)
    }

    fn stats_with(&self, codex_home: Option<&Path>, args: &[&str]) -> std::process::Output {
        let bin = self.home.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
        command
            .arg("stats")
            .args(args)
            .env("HOME", self.home.path())
            .env("PATH", bin)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .current_dir(&self.project);
        if let Some(dir) = codex_home {
            command.env("CODEX_HOME", dir);
        }
        command.output().unwrap()
    }
}

fn stdout_of(out: &std::process::Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A session of every kind of call Codex writes: shell calls as function
/// calls (a grep, a whole read, a ranged read, a codeglance command, a
/// build), an MCP tool as a function call, a local shell call, a patch,
/// and the calls a code-mode script made (a shell read, an MCP tool, a
/// file change); the script's own call and output counted nowhere.
fn every_kind(home: &Home) -> PathBuf {
    let at = |minute: u32| format!("2026-12-01T10:{minute:02}:00.000Z");
    home.rollout(
        "2026/12/01",
        ID,
        &[
            meta(ID, &home.project, &at(0)),
            function_call(&at(1), "c1", "shell", json!({"command": ["bash", "-lc", "rg -n saveOrder src"]})),
            output(&at(1), "c1", "src/a.rs:1"),
            function_call(&at(2), "c2", "exec_command", json!({"cmd": "cat src/a.rs"})),
            output(&at(2), "c2", "fn a() {}"),
            function_call(&at(3), "c3", "shell", json!({"command": ["sed", "-n", "1,5p", "src/b.rs"]})),
            output(&at(3), "c3", "12345"),
            function_call(&at(4), "c4", "shell", json!({"command": ["zsh", "-lc", "codeglance find Cart"]})),
            output(&at(4), "c4", "found"),
            function_call(&at(5), "c5", "mcp__codeglance__read_symbol", json!({"name": "Cart"})),
            output(&at(5), "c5", "struct Cart"),
            item(&at(6), json!({"type": "local_shell_call", "call_id": "c6",
                "action": {"type": "exec", "command": ["cargo", "test"]}})),
            output(&at(6), "c6", "ok"),
            item(&at(7), json!({"type": "custom_tool_call", "call_id": "c7", "name": "apply_patch", "input": "*** Begin Patch"})),
            item(&at(7), json!({"type": "custom_tool_call_output", "call_id": "c7", "output": "done"})),
            item(&at(8), json!({"type": "custom_tool_call", "call_id": "s1", "name": "exec", "input": "await tools.x()"})),
            completed(&at(8), json!({"type": "CommandExecution", "id": "exec-1",
                "command": ["/bin/zsh", "-lc", "head -n 20 src/c.rs"], "aggregated_output": "abc"})),
            completed(&at(8), json!({"type": "McpToolCall", "id": "exec-2", "server": "codeglance",
                "tool": "map_file", "arguments": {"path": "src/c.rs"},
                "result": {"content": [{"type": "text", "text": "outline"}]}})),
            completed(&at(8), json!({"type": "FileChange", "id": "exec-3", "stdout": "M a", "stderr": ""})),
            item(&at(8), json!({"type": "custom_tool_call_output", "call_id": "s1",
                "output": [{"type": "input_text", "text": "everything again"}]})),
            token_count(&at(9), 1000, 600, 50, 1050),
            token_count(&at(9), 1000, 600, 50, 1050),
            token_count(&at(10), 2000, 1500, 20, 3070),
        ],
    )
}

#[test]
fn every_kind_of_codex_call_is_counted_as_claude_code_s_would_be() {
    let home = Home::new();
    let rollout = every_kind(&home);
    let found = codex_sessions(std::slice::from_ref(&rollout), Window::Whole);
    let [session] = found.as_slice() else {
        panic!("{found:?}")
    };
    let counts = &session.counts;
    assert_eq!(session.name, ID);
    assert_eq!(session.date, "2026-12-01");
    assert_eq!(session.subagents, None, "Codex keeps none apart");
    assert_eq!(counts.grep_in_bash, 1);
    assert_eq!(counts.grep, 0);
    assert_eq!(
        (counts.read_whole, counts.read_range),
        (1, 2),
        "cat; sed -n and head"
    );
    assert_eq!(
        counts
            .codeglance
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect::<Vec<_>>(),
        [("cli find", 1), ("map_file", 1), ("read_symbol", 1)]
    );
    assert_eq!(counts.output["grep_in_bash"], 10);
    assert_eq!(counts.output["read_whole"], 9);
    assert_eq!(counts.output["read_range"], 8);
    assert_eq!(counts.output["codeglance"], 5 + 11 + 7);
    assert_eq!(
        counts.output["other"],
        2 + 4 + 3,
        "cargo, apply_patch twice; never the script's"
    );
    assert_eq!(counts.breakdown.other["cargo"].calls, 1);
    assert_eq!(counts.breakdown.other["apply_patch"].calls, 2);
    assert!(
        !counts.breakdown.other.contains_key("exec"),
        "the script is no call"
    );
    let cost = &counts.cost;
    assert_eq!(
        (cost.responses, cost.input, cost.read, cost.output),
        (2, 900, 2100, 70)
    );
    assert!(cost.writes_unknown());
    assert_eq!(counts.breakdown.main.turns, 2);
    assert_eq!(counts.breakdown.main.transcripts, 1);
}

#[test]
fn a_codex_session_prints_nothing_it_does_not_record() {
    let home = Home::new();
    let found = codex_sessions(&[every_kind(&home)], Window::Whole);
    let text = report_of(&found);
    assert!(
        text.starts_with("1 session, newest first:\n"),
        "no subagents: {text}"
    );
    assert!(
        text.contains(&format!(
            "  {}  codex   2026-12-01  codeglance 3  grep 1 (bash 1)  lsp 0  read 1 whole, 2 by range  \
             cost 1.5k (in 900, read 2.1k, out 70)\n",
            &ID[..8]
        )),
        "{text}"
    );
    assert!(
        !text.contains("write") && !text.contains("rebuilds"),
        "{text}"
    );
    assert!(
        text.contains("turns: main 2 turns (1 transcript)\n"),
        "{text}"
    );
    assert!(!text.contains("subagent"), "{text}");
    assert!(!text.contains("codex: "), "one agent: no line by agent");
    for leaked in [
        "saveOrder",
        "src/a.rs",
        "Cart",
        "be kind",
        "everything again",
        "work/shop",
    ] {
        assert!(!text.contains(leaked), "{leaked}: {text}");
    }
    let json: Value = serde_json::from_str(&report_json_of(&found)).unwrap();
    assert_eq!(json["subagents"], Value::Null);
    assert_eq!(json["turns"]["subagent"], Value::Null);
    assert_eq!(json["cache"]["cache_write_5m_tokens"], Value::Null);
    assert_eq!(json["cache"]["rebuilds"], Value::Null);
    assert_eq!(json["cache"]["cache_read_tokens"], 2100);
    assert_eq!(json["cache"]["sessions"][0]["agent"], "codex");
    assert_eq!(json["cache"]["sessions"][0]["rebuilds"], Value::Null);
    assert_eq!(json["cache"]["rebuilds_changed_by_cause"], Value::Null);
    let session = &json["cache"]["sessions"][0];
    assert_eq!(
        (
            &session["changed_causes"],
            &session["rebuilds_changed_by_cause"]
        ),
        (&Value::Null, &Value::Null),
        "Codex records no writes: no cause, not an unknown one"
    );
    assert_eq!(json["by_agent"]["codex"]["sessions"], 1);
}

/// Records a newer Codex may write, a line that is no JSON, one that is
/// no UTF-8, an answer to no call and an item made outside a script are
/// skipped, and the calls around them still count.
#[test]
fn unknown_records_are_skipped_and_the_rest_still_counts() {
    let home = Home::new();
    let at = "2026-12-01T10:00:00Z";
    let path = home.rollout(
        "2026/12/01",
        ID,
        &[
            meta(ID, &home.project, at),
            json!({"timestamp": at, "type": "hologram", "payload": {"type": "function_call"}})
                .to_string(),
            item(
                at,
                json!({"type": "function_call_v2", "call_id": "z", "name": "shell"}),
            ),
            completed(at, json!({"type": "Teleport", "id": "exec-9"})),
            completed(
                at,
                json!({"type": "CommandExecution", "id": "call_9", "command": "rg x src"}),
            ),
            "{\"type\": \"function_call\", broken".to_owned(),
            String::from_utf8_lossy(b"\xff\xfe function_call").into_owned(),
            output(at, "never-asked", "lost"),
            function_call(at, "c1", "shell", json!({"command": "grep -rn x src"})),
            output(at, "c1", "hit"),
        ],
    );
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend_from_slice(b"\xff\xfe\"function_call\"\n");
    fs::write(&path, bytes).unwrap();
    let found = codex_sessions(&[path], Window::Whole);
    assert_eq!(found.len(), 1);
    let counts = &found[0].counts;
    assert_eq!(counts.grep_in_bash, 1);
    assert_eq!(counts.lookups(), 1);
    assert_eq!(counts.output.values().sum::<u64>(), 3);
    assert!(
        counts.breakdown.other.is_empty(),
        "{:?}",
        counts.breakdown.other
    );
}

#[test]
fn a_file_without_a_session_meta_or_not_a_rollout_is_no_session() {
    let home = Home::new();
    let at = "2026-12-01T10:00:00Z";
    let headless = home.rollout(
        "2026/12/01",
        "headless",
        &[function_call(
            at,
            "c1",
            "shell",
            json!({"command": "rg x src"}),
        )],
    );
    let named = home.codex().join("sessions/2026/12/01/notes.jsonl");
    fs::write(&named, meta(ID, &home.project, at) + "\n").unwrap();
    let link = home.codex().join("sessions/2026/12/01/rollout-link.jsonl");
    std::os::unix::fs::symlink(every_kind(&home), &link).unwrap();
    let none = home.codex().join("sessions/2026/12/01/rollout-none.jsonl");
    assert_eq!(
        codex_sessions(&[headless, named, link, none], Window::Whole),
        []
    );
}

/// A session's id is printed only when it is a name; else its file's.
#[test]
fn a_session_id_that_is_no_name_gives_way_to_the_file_s() {
    let home = Home::new();
    let path = home.rollout(
        "2026/12/01",
        "file-name",
        &[meta("\u{1b}[31mred", &home.project, "2026-12-01T10:00:00Z")],
    );
    let found = codex_sessions(&[path], Window::Whole);
    assert_eq!(found[0].name, "rollout-file-name");
}

/// The window counts a rollout's entries by their own time; a recall made
/// while developing (handed a transcript) is not counted.
#[test]
fn the_window_cuts_a_rollout_by_its_entries_times_and_a_development_recall_is_out() {
    let home = Home::new();
    let path = home.rollout(
        "2026/12/10",
        ID,
        &[
            meta(ID, &home.project, "2026-12-10T10:00:00Z"),
            function_call(
                "2026-12-10T10:01:00Z",
                "c1",
                "shell",
                json!({"command": "rg x src"}),
            ),
            token_count("2026-12-10T10:02:00Z", 10, 0, 1, 11),
            function_call(
                "2026-12-13T10:01:00Z",
                "c2",
                "shell",
                json!({"command": "rg y src"}),
            ),
            function_call(
                "2026-12-13T10:01:00Z",
                "c3",
                "shell",
                json!({"command": "codeglance recall --transcript t.jsonl x"}),
            ),
            output("2026-12-13T10:02:00Z", "c1", "late answer to an early call"),
            token_count("2026-12-13T10:03:00Z", 20, 5, 2, 33),
        ],
    );
    let dec_12 = codeglance::stats::epoch_seconds("2026-12-12T00:00:00Z").unwrap();
    let found = codex_sessions(&[path], Window::Since(dec_12));
    let counts = &found[0].counts;
    assert_eq!(found[0].counted_from.as_deref(), Some("12-13"));
    assert_eq!(found[0].date, "2026-12-13");
    assert_eq!(counts.grep_in_bash, 1);
    assert!(counts.codeglance.is_empty(), "{:?}", counts.codeglance);
    assert_eq!(
        counts.output["grep_in_bash"], 28,
        "the answer is counted when it came"
    );
    assert_eq!(
        (counts.cost.responses, counts.cost.input, counts.cost.read),
        (1, 15, 5)
    );
    assert_eq!(counts.breakdown.main.turns, 1);
    let quiet = home.rollout(
        "2026/12/10",
        OTHER_ID,
        &[
            meta(OTHER_ID, &home.project, "2026-12-10T10:00:00Z"),
            function_call(
                "2026-12-10T10:01:00Z",
                "c1",
                "shell",
                json!({"command": "rg x src"}),
            ),
            token_count("2026-12-13T10:03:00Z", 20, 5, 2, 33),
        ],
    );
    let found = codex_sessions(&[quiet], Window::Since(dec_12));
    assert_eq!(
        (found[0].date.as_str(), found[0].counts.grep_in_bash),
        ("", 0),
        "a call before the window dates nothing"
    );
    let dec_14 = codeglance::stats::epoch_seconds("2026-12-14T00:00:00Z").unwrap();
    assert_eq!(
        codex_sessions(
            &[home
                .codex()
                .join("sessions/2026/12/10")
                .join(format!("rollout-{ID}.jsonl"))],
            Window::Since(dec_14)
        ),
        []
    );
}

#[test]
fn the_project_s_codex_sessions_are_counted_and_another_folder_s_left_out() {
    let home = Home::new();
    every_kind(&home);
    home.rollout(
        "2026/12/02",
        OTHER_ID,
        &[
            meta(
                OTHER_ID,
                Path::new("/somewhere/else"),
                "2026-12-02T10:00:00Z",
            ),
            function_call(
                "2026-12-02T10:01:00Z",
                "c1",
                "shell",
                json!({"command": "rg z src"}),
            ),
        ],
    );
    let text = stdout_of(&home.stats(&[]));
    assert!(
        text.starts_with("profile: ~/.claude\ncodex: ~/.codex\n1 session, newest first:\n"),
        "no Claude session here is no error while Codex has some: {text}"
    );
    assert!(text.contains("grep 1 (bash 1)"), "{text}");
    assert!(!text.contains(&OTHER_ID[..8]), "{text}");
    let text = stdout_of(&home.stats(&["--sessions", "1"]));
    assert!(text.contains(&ID[..8]), "{text}");
}

#[test]
fn codex_home_names_the_codex_directory_and_says_so() {
    let home = Home::new();
    every_kind(&home);
    let moved = home.home.path().join("cx");
    fs::rename(home.codex(), &moved).unwrap();
    let text = stdout_of(&home.stats_with(Some(&moved), &[]));
    assert!(
        text.starts_with("profile: ~/.claude\ncodex: ~/cx (from CODEX_HOME)\n"),
        "{text}"
    );
    assert!(text.contains(&ID[..8]), "{text}");
    let out = home.stats(&[]);
    assert!(
        !out.status.success(),
        "no ~/.codex now, and no Claude session"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("no Claude Code sessions"));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "profile: ~/.claude\n",
        "no Codex line"
    );
}

/// Claude Code's and Codex's sessions of the project, newest first, each
/// marked by its agent, totals by agent and together.
#[test]
fn mixed_sessions_are_totalled_by_agent_and_together() {
    let home = Home::new();
    every_kind(&home);
    let older = home.claude("bbbb2222", "2026-11-20T00:00:00Z");
    let day_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
    fs::File::options()
        .write(true)
        .open(older)
        .unwrap()
        .set_modified(day_ago)
        .unwrap();
    home.claude("aaaa1111", "2026-12-03T00:00:00Z");
    let text = stdout_of(&home.stats(&[]));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[2], "3 sessions and 0 subagents, newest first:",
        "{text}"
    );
    assert!(
        lines[3].starts_with("  aaaa1111  claude  2026-12-03  "),
        "{text}"
    );
    assert!(
        lines[4].starts_with(&format!("  {}  codex   2026-12-01  ", &ID[..8])),
        "{text}"
    );
    assert!(
        lines[5].starts_with("  bbbb2222  claude  2026-11-20  "),
        "{text}"
    );
    assert_eq!(
        lines[6], "claude: codeglance 0  grep 2 (bash 0)  lsp 0  read 0 whole, 0 by range",
        "{text}"
    );
    assert_eq!(
        lines[7],
        "codex: codeglance 3  grep 1 (bash 1)  lsp 0  read 1 whole, 2 by range  \
         cost 1.5k (in 900, read 2.1k, out 70)",
        "{text}"
    );
    assert_eq!(
        lines[8],
        "all: codeglance 3  grep 3 (bash 1)  lsp 0  read 1 whole, 2 by range  \
         cost 1.5k (in 900, read 2.1k, out 70)",
        "{text}"
    );
    assert!(
        text.contains("turns: main 4 turns (3 transcripts), subagent 0 turns (0 transcripts)"),
        "{text}"
    );

    let out = home.stats(&["--json"]);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "profile: ~/.claude\ncodex: ~/.codex\n"
    );
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["sessions"], 3);
    assert_eq!(json["subagents"], 0);
    assert_eq!(json["grep_calls"], 3);
    assert_eq!(json["by_agent"]["claude"]["grep_calls"], 2);
    assert_eq!(json["by_agent"]["claude"]["subagents"], 0);
    assert_eq!(json["by_agent"]["codex"]["grep_calls"], 1);
    assert_eq!(json["by_agent"]["codex"]["subagents"], Value::Null);
    assert_eq!(json["by_agent"]["codex"]["cache"]["rebuilds"], Value::Null);
    let agents: Vec<&str> = json["cache"]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["agent"].as_str().unwrap())
        .collect();
    assert_eq!(agents, ["claude", "codex", "claude"]);
}

/// `--config-dir` takes a Codex directory, told by its `sessions/` folder,
/// and says so: every project's rollouts of the latest days, or with
/// `--sessions` the project's latest; a Claude Code one as before, alone;
/// one that is neither is refused, naming both kinds.
#[test]
fn config_dir_takes_a_directory_of_either_kind_and_says_which() {
    let home = Home::new();
    let recent = chrono_free_today();
    home.rollout(
        &recent.0,
        ID,
        &[
            meta(ID, &home.project, &recent.1),
            function_call(&recent.1, "c1", "shell", json!({"command": "rg x src"})),
        ],
    );
    home.rollout(
        &recent.0,
        OTHER_ID,
        &[
            meta(OTHER_ID, Path::new("/somewhere/else"), &recent.1),
            function_call(&recent.1, "c1", "mcp__codeglance__find_symbol", json!({})),
        ],
    );
    home.rollout(
        "2020/01/01",
        "old",
        &[
            meta("old", &home.project, "2020-01-01T00:00:00Z"),
            function_call(
                "2020-01-01T00:00:00Z",
                "c1",
                "shell",
                json!({"command": "rg x src"}),
            ),
        ],
    );
    home.claude("aaaa1111", "2026-12-03T00:00:00Z");
    let codex = home.codex();
    let codex = codex.to_str().unwrap();

    let text = stdout_of(&home.stats(&["--config-dir", codex, "--days", "3"]));
    assert!(
        text.starts_with("codex: ~/.codex (from --config-dir)\n2 sessions, newest first:\n"),
        "{text}"
    );
    assert!(
        !text.contains("profile:") && !text.contains("claude"),
        "Codex's alone: {text}"
    );
    assert!(
        text.contains("all: codeglance 1  grep 1 (bash 1)"),
        "{text}"
    );

    let text = stdout_of(&home.stats(&["--config-dir", codex, "--sessions", "5"]));
    assert!(
        text.contains("2 sessions, newest first:") && text.contains("  old  codex   2020-01-01  "),
        "the project's latest, whenever: {text}"
    );

    let claude = home.home.path().join(".claude");
    let text =
        stdout_of(&home.stats(&["--config-dir", claude.to_str().unwrap(), "--sessions", "5"]));
    assert!(
        text.starts_with("profile: ~/.claude (from --config-dir)\n1 session and 0 subagents"),
        "{text}"
    );
    assert!(!text.contains("codex"), "Claude Code's alone: {text}");

    let neither = home.home.path().join("plain");
    fs::create_dir_all(&neither).unwrap();
    let out = home.stats(&["--config-dir", neither.to_str().unwrap()]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("is not a Claude Code configuration") && said.contains("nor a Codex"),
        "{said}"
    );
}

/// Today's day folder and a time in it, in UTC, without a time library:
/// the day folder of the window `--days 3` must hold.
fn chrono_free_today() -> (String, String) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let mut day = now / 86_400;
    // Civil from days (Howard Hinnant's algorithm).
    day += 719_468;
    let era = day.div_euclid(146_097);
    let doe = day - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        format!("{y:04}/{m:02}/{d:02}"),
        format!("{y:04}-{m:02}-{d:02}T00:00:01Z"),
    )
}

#[test]
fn two_lists_newest_first_merge_newest_first_each_keeping_its_order() {
    let home = Home::new();
    let early = home.claude("aaaa1111", "2026-12-01T00:00:00Z");
    let late = home.claude("bbbb2222", "2026-12-05T00:00:00Z");
    let claude = sessions(&[late, early], Window::Whole, None);
    let codex = codex_sessions(&[every_kind(&home)], Window::Whole);
    let names: Vec<String> = newest_first(claude.clone(), codex.clone())
        .into_iter()
        .map(|session| session.name)
        .collect();
    assert_eq!(
        names,
        ["bbbb2222", "aaaa1111", ID],
        "the same date: the first list's first"
    );
    let names: Vec<String> = newest_first(codex, claude)
        .into_iter()
        .map(|session| session.name)
        .collect();
    assert_eq!(names, ["bbbb2222", ID, "aaaa1111"]);
}

#[test]
fn search_followups_exclude_parallel_calls_new_turns_and_late_calls() {
    let home = Home::new();
    let at = |m: u8| format!("2026-12-01T10:{m:02}:00Z");
    let search = |m, id: &str| function_call(&at(m), id, "mcp__codeglance__search_code", json!({}));
    let path = home.rollout(
        "2026/12/01",
        ID,
        &[
            meta(ID, &home.project, &at(0)),
            search(0, "abandoned"),
            item(&at(0), json!({"type":"message","role":"user","content":[]})),
            search(0, "a"),
            search(0, "b"),
            output(&at(0), "b", ""),
            output(&at(0), "a", ""),
            search(1, "c"),
            output(&at(1), "c", ""),
            item(&at(1), json!({"type":"message","role":"user","content":[]})),
            search(2, "d"),
            output(&at(2), "d", ""),
            search(5, "e"),
            output(&at(5), "e", ""),
            search(7, "f"),
            output(&at(7), "f", ""),
            function_call(&at(8), "g", "exec_command", json!({"cmd":"cargo test"})),
        ],
    );
    let summary =
        |window| codeglance::stats::adoption(&codex_sessions(std::slice::from_ref(&path), window));
    assert_eq!(
        summary(Window::Whole)["search_followups"],
        json!({
            "search_again":1, "read_or_navigate":0, "grep_or_lsp":0, "other":1
        })
    );
    let since = codeglance::stats::epoch_seconds(&at(6)).unwrap();
    assert_eq!(
        summary(Window::Since(since))["search_followups"]["search_again"],
        0
    );
}
