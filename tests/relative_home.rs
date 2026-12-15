//! An empty or relative `HOME` is no home: read against the current
//! directory it would put the caches, the sessions' files, the orientation,
//! the board, the grammars and the model into the repository. Every store
//! keeps nothing then, as with `HOME` unset, and the repository stays clean.

#![cfg(unix)]

mod support;

use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use support::TempRepo;

/// The values of `HOME` that are no home directory.
const NOT_A_HOME: [&str; 4] = ["", ".", "rel/home", "./rel"];
/// Where a download would go: nowhere, so a broken check cannot fetch.
const NO_PROXY: &str = "http://127.0.0.1:9";

fn command(repo: &TempRepo, home: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
    command
        .env("HOME", home)
        .env_remove("CODEGLANCE_GRAMMARS")
        .env_remove("CODEGLANCE_MODEL")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env("https_proxy", NO_PROXY)
        .env("HTTPS_PROXY", NO_PROXY)
        .env("http_proxy", NO_PROXY)
        .env("ALL_PROXY", NO_PROXY)
        .current_dir(repo.root());
    command
}

fn run(repo: &TempRepo, home: &str, args: &[&str]) -> Output {
    command(repo, home).args(args).output().unwrap()
}

fn hook(repo: &TempRepo, home: &str, event: &Value) -> Output {
    let mut child = command(repo, home)
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn event(name: &str, cwd: &Path) -> Value {
    json!({
        "hook_event_name": name,
        "session_id": "s1",
        "transcript_path": "/p/s1.jsonl",
        "cwd": cwd,
        // Drawn into the orientation arm: its subagent start lists the repository.
        "agent_id": "a2",
        "agent_type": "Explore",
        "prompt": "hello",
        "tool_name": "Read",
        "tool_input": {"file_path": cwd.join("a.ts")},
        "tool_response": {},
    })
}

fn fixture() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("a.ts", "export const a = 1;\n").commit();
    repo
}

/// Nothing new in the repository, ignored files included.
fn assert_clean(repo: &TempRepo, after: &str) {
    let status = repo.git(&["status", "--porcelain", "--ignored"]);
    assert_eq!(status, "", "after {after}");
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn map_and_find_keep_no_cache_in_the_repository() {
    for home in NOT_A_HOME {
        let repo = fixture();
        assert!(run(&repo, home, &["map", "."]).status.success());
        assert!(run(&repo, home, &["find", "a"]).status.success());
        assert_clean(&repo, &format!("map with HOME={home:?}"));
        let again = String::from_utf8(run(&repo, home, &["map", "."]).stdout).unwrap();
        assert!(again.contains("1 files"), "{again}");
    }
}

#[test]
fn hook_events_keep_no_orientation_or_session_files_in_the_repository() {
    for home in NOT_A_HOME {
        let repo = fixture();
        for name in [
            "SessionStart",
            "SubagentStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PostCompact",
        ] {
            let out = hook(&repo, home, &event(name, repo.root()));
            assert!(out.status.success(), "{name}: {}", stderr(&out));
            assert_clean(&repo, &format!("{name} with HOME={home:?}"));
        }
    }
}

#[test]
fn the_board_is_refused_and_writes_nothing_into_the_repository() {
    for home in NOT_A_HOME {
        let repo = fixture();
        for args in [&["note", "x"][..], &["claim", "a.ts"], &["board"]] {
            let out = run(&repo, home, args);
            assert!(!out.status.success(), "{args:?} with HOME={home:?}");
            assert!(
                stderr(&out).contains("set HOME to an absolute path"),
                "{}",
                stderr(&out)
            );
        }
        assert_clean(&repo, &format!("the board with HOME={home:?}"));
    }
}

#[test]
fn grammars_have_no_folder_and_nothing_is_downloaded() {
    for home in NOT_A_HOME {
        let repo = fixture();
        let list = String::from_utf8(run(&repo, home, &["grammar", "list"]).stdout).unwrap();
        assert!(list.starts_with("grammars in none"), "{list}");
        let add = run(&repo, home, &["grammar", "add", "csharp"]);
        assert!(!add.status.success());
        assert_clean(&repo, &format!("grammar add with HOME={home:?}"));
    }
}

#[test]
fn the_model_has_no_folder_and_nothing_is_downloaded() {
    for home in NOT_A_HOME {
        let repo = fixture();
        let out = run(&repo, home, &["model"]);
        assert!(!out.status.success());
        if cfg!(target_os = "macos") {
            assert!(
                stderr(&out).contains("HOME is not an absolute path"),
                "{}",
                stderr(&out)
            );
        }
        assert_clean(&repo, &format!("model with HOME={home:?}"));
    }
}

#[test]
fn a_server_tidies_no_sessions_folder_inside_the_repository() {
    for home in NOT_A_HOME {
        let repo = TempRepo::new();
        let kept = Path::new(home).join(".cache/codeglance/sessions/s1/summary.txt");
        repo.write(kept.to_str().unwrap(), "a committed file\n")
            .commit();
        // It stops at once, no client on its input: the tidying comes first.
        command(&repo, home)
            .arg("serve")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(repo.root().join(&kept).is_file(), "HOME={home:?}");
        assert_clean(&repo, &format!("serve with HOME={home:?}"));
    }
}

#[test]
fn stats_reads_no_configuration_from_the_repository() {
    for home in NOT_A_HOME {
        let repo = fixture();
        let out = run(&repo, home, &["stats"]);
        assert!(!out.status.success());
        assert!(
            stderr(&out).contains("no Claude Code configuration"),
            "{}",
            stderr(&out)
        );
    }
}
