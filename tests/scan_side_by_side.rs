//! A scan asks git for the index and for the working tree at the same time.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

/// The blob id git gives an empty file.
const EMPTY_BLOB: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";

/// How long the stand-in waits for the other question, in tenths of a
/// second: seconds, since a script just written takes a while to start the
/// first time.
const WAIT_TENTHS: u32 = 150;

/// A `git` whose `ls-files` and `status` each answer only once the other
/// has started: asked one after the other, the first gives up and fails.
fn stand_in(marks: &std::path::Path) -> String {
    let marks = marks.display();
    format!(
        r#"#!/bin/sh
meet() {{
  touch "{marks}/$1"
  i=0
  while [ ! -e "{marks}/$2" ]; do
    i=$((i + 1)); [ $i -gt {WAIT_TENTHS} ] && exit 1
    sleep 0.1
  done
}}
case " $* " in
  *" ls-files "*) meet index tree; printf 'H 100644 {EMPTY_BLOB} 0\ta.ts\000' ;;
  *" status "*) meet tree index ;;
  *" config "*) ;;
  *) exit 1 ;;
esac
"#
    )
}

/// Run as a program, so the stand-in is first on its PATH alone.
#[test]
fn the_index_and_the_working_tree_are_asked_at_the_same_time() {
    let bin = tempfile::tempdir().unwrap();
    let marks = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join(".git")).unwrap();
    fs::write(root.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(root.path().join("a.ts"), "").unwrap();
    let git = bin.path().join("git");
    fs::write(&git, stand_in(marks.path())).unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap()
    );

    let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["file", "a.ts"])
        .current_dir(root.path())
        .env("PATH", path)
        .env("HOME", root.path())
        .output()
        .unwrap();
    let said =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("0 lines"), "{said}");
}
