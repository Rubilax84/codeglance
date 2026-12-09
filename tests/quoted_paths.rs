//! A file whose name git quotes in a diff (a `"` or a `\` in it) is one
//! the diff changed like any other: `review --diff`, `similar --diff` and
//! the commit guard read the same headers.

mod support;

use codeglance::diff::{since, touched};
use std::process::Command;
use support::TempRepo;

const QUOTED: &str = "we\"ird.ts";

fn changed() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(QUOTED, "export function a() {}\n")
        .write("back\\slash.ts", "export function b() {}\n")
        .write("plain.ts", "export function c() {}\n")
        .commit();
    repo.write(
        QUOTED,
        "export function a() {}\nexport function grown() {}\n",
    )
    .write(
        "back\\slash.ts",
        "export function b() {}\nexport function d() {}\n",
    )
    .write(
        "plain.ts",
        "export function c() {}\nexport function e() {}\n",
    );
    repo
}

#[test]
fn a_file_whose_name_git_quotes_is_in_the_diff() {
    let repo = changed();
    let hunks = since(&repo.scan(), "HEAD").unwrap();
    for path in [QUOTED, "back\\slash.ts", "plain.ts"] {
        assert!(hunks.contains_key(path), "{path}: {hunks:?}");
    }
    let touched = touched(
        "diff --git \"a/we\\\"ird.ts\" \"b/we\\\"ird.ts\"\n\
         --- \"a/we\\\"ird.ts\"\n+++ \"b/we\\\"ird.ts\"\n@@ -1 +1,2 @@\n x\n+y\n",
    );
    assert!(touched.contains_key(QUOTED), "{touched:?}");
}

#[test]
fn review_of_the_diff_names_a_file_git_quotes() {
    let repo = changed();
    let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["review", "--diff", "HEAD"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("grown"), "{text}");
    assert!(text.contains("we\"ird.ts"), "{text}");
}
