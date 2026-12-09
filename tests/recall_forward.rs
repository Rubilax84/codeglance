//! `codeglance recall`, moved to envai, forwards to `envai recall`.

use std::path::Path;
use std::process::{Command, Output};

const MOVED: &str = "codeglance recall moved to envai";

/// `codeglance <args>` with `path` as its whole `PATH`.
fn codeglance(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .env("PATH", path)
        .output()
        .unwrap()
}

/// A folder holding a stand-in `envai` that prints each argument on a
/// line of its own and exits 7.
fn fake_envai() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let envai = dir.path().join("envai");
    std::fs::write(&envai, "#!/bin/sh\nprintf '[%s]\\n' \"$@\"\nexit 7\n").unwrap();
    std::fs::set_permissions(&envai, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn recall_runs_envai_recall_with_the_arguments_as_given() {
    let bin = fake_envai();
    let out = codeglance(
        bin.path(),
        &["recall", "auth bug", "--session", "abc", "$(touch x); echo"],
    );
    assert_eq!(out.status.code(), Some(7), "envai's exit status");
    assert_eq!(
        text(&out.stdout),
        "[recall]\n[auth bug]\n[--session]\n[abc]\n[$(touch x); echo]\n"
    );
    let err = text(&out.stderr);
    assert_eq!(
        err,
        format!("{MOVED}; running: envai recall auth bug --session abc $(touch x); echo\n")
    );
    assert!(!bin.path().join("x").exists() && !Path::new("x").exists());
}

#[test]
fn the_old_options_are_dropped_and_named() {
    let bin = fake_envai();
    let out = codeglance(
        bin.path(),
        &[
            "recall",
            "auth",
            "--sessions",
            "30",
            "--transcript=/t/a.jsonl",
        ],
    );
    assert_eq!(text(&out.stdout), "[recall]\n[auth]\n");
    let err = text(&out.stderr);
    assert_eq!(
        err,
        format!(
            "{MOVED}; running: envai recall auth (dropped, envai does not take them: \
             --sessions 30 --transcript=/t/a.jsonl)\n"
        )
    );
}

#[test]
fn without_envai_recall_says_where_it_lives_and_exits_2() {
    let empty = tempfile::tempdir().unwrap();
    let out = codeglance(empty.path(), &["recall", "auth"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let err = text(&out.stderr);
    assert!(
        err.contains(MOVED)
            && err.contains("https://gitlab.com/dryaglin.andrei/envai")
            && err.contains("`envai recall auth`"),
        "{err}"
    );
}

#[test]
fn recall_is_hidden_from_help() {
    let empty = tempfile::tempdir().unwrap();
    let help = text(&codeglance(empty.path(), &["--help"]).stdout);
    assert!(
        help.contains("Commands:") && !help.contains("recall"),
        "{help}"
    );
}
