//! How often a hook starts git: once for a call that reads many files, not
//! once for each of them.

mod support;

use codeglance::hook::TOGETHER_LINES;
use serde_json::json;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use support::TempRepo;
use support::hook_run::hook_with_env;

const FILES: usize = 40;
/// The lines of each, so that the files git keeps pass the lines read
/// together and two of them do not.
const EACH: usize = TOGETHER_LINES / (FILES - FILES / 10) + 1;

/// A `git` first on the path that logs each call to `log` and runs git.
fn logging_git(bin: &Path, log: &Path) -> std::ffi::OsString {
    let real = String::from_utf8(
        std::process::Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
        log.display(),
        real.trim()
    );
    fs::write(bin.join("git"), script).unwrap();
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = bin.as_os_str().to_owned();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    path
}

#[test]
fn files_read_together_are_asked_of_git_in_one_call() {
    let repo = TempRepo::new();
    repo.write(".gitignore", "src/vendor*.ts\n");
    for n in 0..FILES {
        let name = match n % 10 {
            0 => format!("src/vendor{n}.ts"),
            _ => format!("src/f{n}.ts"),
        };
        repo.write(&name, &"export const x = 1;\n".repeat(EACH));
    }
    repo.commit();
    let tools = tempfile::tempdir().unwrap();
    let log = tools.path().join("calls");
    let path = logging_git(tools.path(), &log);
    let home = tempfile::tempdir().unwrap();
    let hook = |command: &str| {
        let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
            "cwd": repo.root(), "tool_input": {"command": command}});
        hook_with_env(&event, home.path(), &[("PATH", OsStr::new(&path))])
    };
    let asked = || {
        let calls = fs::read_to_string(&log).unwrap_or_default();
        calls
            .lines()
            .filter(|call| call.contains("check-ignore"))
            .count()
    };
    assert_eq!(hook("cat src/f1.ts src/f2.ts"), "");
    assert_eq!(asked(), 0, "a read no rule refuses asks git nothing");
    let out = hook("cat src/*.ts src/f1.ts");
    assert!(out.contains("deny"), "{out}");
    assert!(
        !out.contains("vendor"),
        "an ignored file is left out: {out}"
    );
    assert_eq!(asked(), 1);
}

#[test]
fn a_grep_of_several_paths_for_several_names_scans_the_repository_once() {
    let repo = TempRepo::new();
    for dir in ["a", "b", "c"] {
        repo.write(
            &format!("{dir}/x.ts"),
            "export class Cart {}\nexport function save() {}\n",
        );
    }
    repo.commit();
    let tools = tempfile::tempdir().unwrap();
    let log = tools.path().join("calls");
    let path = logging_git(tools.path(), &log);
    let home = tempfile::tempdir().unwrap();
    let command = r"grep -rn -e 'class Cart\b' -e 'function save\b' a b c";
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
        "cwd": repo.root(), "tool_input": {"command": command}});
    let out = hook_with_env(&event, home.path(), &[("PATH", OsStr::new(&path))]);
    assert!(out.contains("deny"), "{out}");
    let calls = fs::read_to_string(&log).unwrap_or_default();
    let scans = calls
        .lines()
        .filter(|call| call.contains("ls-files"))
        .count();
    assert_eq!(scans, 1, "{calls}");
}
