//! The commands a guard's refusal tells the agent to run name their paths
//! from the event's cwd, where the agent runs them and where the command
//! line takes a path from: run from there, each one works.

mod support;

use codeglance::hook::LONG_FILE_LINES;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;
use support::TempRepo;
use support::hook_run::{hook_at_home, refused, source};

/// The reason the hook refused `event` with, run with `home` as the home.
fn reason(event: Value, home: &Path) -> String {
    refused(&hook_at_home(&event, home)).expect("refused")
}

fn read_event(cwd: &Path, file: &Path) -> Value {
    json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": cwd,
           "tool_input": {"file_path": file}})
}

fn bash_event(cwd: &Path, command: &str) -> Value {
    json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": cwd,
           "tool_input": {"command": command}})
}

/// The first command between backticks in `reason` that starts with
/// `prefix`, as its words.
fn command_in(reason: &str, prefix: &str) -> Vec<String> {
    let start = reason.find(&format!("`{prefix}")).expect(reason) + 1;
    let length = reason[start..].find('`').unwrap();
    reason[start..start + length]
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// `words`, a codeglance command, run from `cwd`: it must succeed.
fn runs_from(cwd: &Path, words: &[String], home: &Path) -> String {
    assert_eq!(words[0], "codeglance");
    let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(&words[1..])
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("CODEGLANCE_MODEL")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{words:?} from {cwd:?}: {stderr}");
    String::from_utf8(out.stdout).unwrap()
}

fn web_app() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("apps/web/src/long.ts", &source(LONG_FILE_LINES * 2))
        .write("libs/cart/long.ts", &source(LONG_FILE_LINES * 2))
        .write(
            "apps/web/src/cart.ts",
            "export class Cart {\n  total() {\n    return 1;\n  }\n}\n",
        )
        .commit();
    repo
}

#[test]
fn a_refused_read_below_the_root_names_the_file_from_the_cwd() {
    let repo = web_app();
    let home = tempfile::tempdir().unwrap();
    let web = repo.root().join("apps/web");
    let text = reason(read_event(&web, &web.join("src/long.ts")), home.path());
    let lines = format!("{} lines", LONG_FILE_LINES * 2);
    assert!(
        text.starts_with(&format!("apps/web/src/long.ts is {lines}")),
        "{text}"
    );
    assert!(text.contains("`codeglance file src/long.ts`"), "{text}");
    assert!(
        text.contains("more lines: `codeglance file src/long.ts` prints all of it"),
        "the capped outline names it from the cwd too: {text}"
    );
    let outline = runs_from(&web, &command_in(&text, "codeglance file"), home.path());
    assert!(outline.contains(&lines), "{outline}");
    let beside = reason(
        read_event(&web, &repo.root().join("libs/cart/long.ts")),
        home.path(),
    );
    let words = command_in(&beside, "codeglance file");
    assert_eq!(words[2], "../../libs/cart/long.ts", "{beside}");
    runs_from(&web, &words, home.path());
}

#[test]
fn a_cat_below_the_root_is_named_from_the_cwd_and_at_the_root_from_there() {
    let repo = web_app();
    let home = tempfile::tempdir().unwrap();
    let web = repo.root().join("apps/web");
    let text = reason(bash_event(&web, "cat src/long.ts"), home.path());
    let words = command_in(&text, "codeglance file");
    assert_eq!(words[2], "src/long.ts", "{text}");
    runs_from(&web, &words, home.path());
    let at_root = reason(
        bash_event(repo.root(), "cd apps/web && cat src/long.ts"),
        home.path(),
    );
    let words = command_in(&at_root, "codeglance file");
    assert_eq!(words[2], "apps/web/src/long.ts", "{at_root}");
    runs_from(repo.root(), &words, home.path());
}

/// A grep of one file is answered with the read of that file: `--in` named
/// from the cwd works there even where the cwd holds a folder named like
/// the path from the root.
#[test]
fn a_refused_grep_below_the_root_reads_the_file_named_from_the_cwd() {
    let repo = web_app();
    repo.write("apps/web/apps/web/src/cart.ts", "export class Basket {}\n")
        .commit();
    let home = tempfile::tempdir().unwrap();
    let web = repo.root().join("apps/web");
    let text = reason(
        bash_event(&web, "grep -n 'class Cart' src/cart.ts"),
        home.path(),
    );
    let words = command_in(&text, "codeglance read");
    assert_eq!(words, ["codeglance", "read", "Cart", "--in", "src/cart.ts"]);
    let body = runs_from(&web, &words, home.path());
    assert!(body.contains("export class Cart"), "{body}");
}
