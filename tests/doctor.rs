//! `codeglance doctor` as a person runs it: a temporary home, the agents'
//! files written there, and the exit status and the JSON a script reads.

#![cfg(unix)]

mod support;

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use support::TempRepo;

/// What would move the agents' places or the model away from the home.
const MOVED: [&str; 3] = ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "CODEGLANCE_MODEL"];

fn doctor(dir: &Path, home: &Path, args: &[&str]) -> Output {
    let bin = home.join("bin");
    let path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
    command
        .arg("doctor")
        .args(args)
        .current_dir(dir)
        .env("HOME", home)
        .env("PATH", path);
    for name in MOVED {
        command.env_remove(name);
    }
    command.output().unwrap()
}

/// A home with this `codeglance` on its PATH (a link to it), registered
/// in Claude Code and its hook installed.
fn set_up_home() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let program = home.path().join("bin/codeglance");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_codeglance"), &program).unwrap();
    let servers =
        json!({"mcpServers": {"codeglance": {"command": "codeglance", "args": ["serve"]}}});
    fs::write(home.path().join(".claude.json"), servers.to_string()).unwrap();
    let hooks = json!({"hooks": {"PreToolUse": [{"hooks": [{"command": "codeglance hook"}]}]}});
    fs::create_dir_all(home.path().join(".claude")).unwrap();
    fs::write(home.path().join(".claude/settings.json"), hooks.to_string()).unwrap();
    home
}

fn report(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).expect("doctor --json prints one JSON object")
}

#[test]
fn a_working_setup_exits_zero_and_lists_every_check() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = set_up_home();
    let out = doctor(repo.root(), home.path(), &[]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(0), "{text}");
    for line in [
        "✓ repository",
        "✓ cache",
        "semantic search",
        "✓ Claude Code server",
        "✓ Claude Code hooks",
        "! Codex server",
        "! Antigravity hooks",
        "✓ version",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(
        !text.contains(&*home.path().to_string_lossy()),
        "the home is shown as ~: {text}"
    );
}

#[test]
fn the_json_report_has_one_entry_per_check_and_says_whether_all_is_well() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = set_up_home();
    let out = doctor(repo.root(), home.path(), &["--json"]);
    assert_eq!(out.status.code(), Some(0));
    let report = report(&out);
    assert_eq!(report["ok"], true);
    let checks = report["checks"].as_array().unwrap();
    assert_eq!(
        checks.len(),
        10,
        "repository, cache, model, 3 x (server, hooks), version"
    );
    for check in checks {
        let keys: Vec<&str> = check
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, ["detail", "hint", "name", "state"], "{check}");
        assert!(["ok", "warn", "fail"].contains(&check["state"].as_str().unwrap()));
    }
}

#[test]
fn a_broken_configuration_exits_one_and_names_it() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = set_up_home();
    fs::write(home.path().join(".claude.json"), "{\"mcpServers\": ").unwrap();
    let out = doctor(repo.root(), home.path(), &["--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report = report(&out);
    assert_eq!(report["ok"], false);
    let server = &report["checks"][3];
    assert_eq!(
        (&server["name"], &server["state"]),
        (&json!("Claude Code server"), &json!("fail"))
    );
    assert_eq!(server["hint"], "fix ~/.claude.json");
}

#[test]
fn a_registration_of_another_codeglance_is_a_warning_and_exits_zero() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = set_up_home();
    let other = home.path().join("dev/codeglance");
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other, "").unwrap();
    fs::set_permissions(&other, fs::Permissions::from_mode(0o755)).unwrap();
    let servers = json!({"mcpServers": {"codeglance": {"command": other.to_str().unwrap()}}});
    fs::write(home.path().join(".claude.json"), servers.to_string()).unwrap();
    let out = doctor(repo.root(), home.path(), &["--json"]);
    assert_eq!(out.status.code(), Some(0));
    let server = &report(&out)["checks"][3];
    assert_eq!(server["state"], "warn", "{server}");
    assert_eq!(
        server["detail"],
        "registered (user scope) in ~/.claude.json: runs another codeglance than this one (~/dev/codeglance)"
    );
}

#[test]
fn outside_every_repository_it_exits_one_and_says_where_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let home = set_up_home();
    let out = doctor(dir.path(), home.path(), &[]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert!(text.starts_with("✗ repository"), "{text}");
}
