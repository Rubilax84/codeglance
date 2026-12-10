//! After a grep in Bash that asked where a name is defined, the hook says
//! where, once the grep's own output and the files' outlines agree, and
//! no more than a few times in one context.

mod support;

use codeglance::hook::{HINTS_PER_CONTEXT, MOST_FILES, MOST_PLACES};
use serde_json::{Value, json};
use std::path::Path;
use support::TempRepo;
use support::hook_run::hook_at_home;

const CART: &str = "export class Cart {\n  total() { return 0; }\n}\n\
                    // class Basket was here\nexport function price() { return 1; }\n";
/// What `grep -rn 'class Cart' src` prints in the fixture.
const CART_LINE: &str = "src/cart.ts:1:export class Cart {\n";
const DEFINED: &str = "is defined at";

fn repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("src/cart.ts", CART).commit();
    repo
}

/// One home and one transcript for the hook's sessions.
struct Session {
    home: tempfile::TempDir,
}

impl Session {
    fn new() -> Session {
        Session {
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn transcript(&self, name: &str) -> String {
        self.home
            .path()
            .join(format!("p/{name}.jsonl"))
            .display()
            .to_string()
    }

    /// The `PostToolUse` event of a Bash call run in `cwd`.
    fn bash(&self, cwd: &Path, command: &str, stdout: &str) -> Value {
        json!({"hook_event_name": "PostToolUse", "tool_name": "Bash", "cwd": cwd,
               "session_id": "s", "transcript_path": self.transcript("session-1"),
               "tool_input": {"command": command},
               "tool_response": {"stdout": stdout, "stderr": "", "interrupted": false}})
    }

    fn hint(&self, event: &Value) -> Option<String> {
        hint(&hook_at_home(event, self.home.path()))
    }
}

/// The hint the hook added, if it did.
fn hint(out: &str) -> Option<String> {
    if out.is_empty() {
        return None;
    }
    let answer: Value = serde_json::from_str(out).unwrap();
    let context = answer["hookSpecificOutput"]["additionalContext"].as_str()?;
    context
        .lines()
        .find(|line| line.contains(DEFINED))
        .map(str::to_owned)
}

#[test]
fn a_grep_for_a_definition_is_told_where_it_is_and_the_tool() {
    let repo = repo();
    let session = Session::new();
    let event = session.bash(repo.root(), "grep -rn 'class Cart' src", CART_LINE);
    assert_eq!(
        session.hint(&event).as_deref(),
        Some(
            "`Cart` is defined at src/cart.ts:1 (class). Next time, `read_symbol name=\"Cart\"` \
             (codeglance MCP) or `codeglance read Cart` prints just its lines."
        )
    );
}

#[test]
fn a_grep_of_one_file_names_the_file_it_was_given() {
    let repo = repo();
    let session = Session::new();
    let event = session.bash(
        repo.root(),
        "grep -n 'function price' src/cart.ts",
        "5:export function price() { return 1; }\n",
    );
    let hint = session.hint(&event).unwrap();
    assert!(
        hint.starts_with("`price` is defined at src/cart.ts:5 (function)."),
        "{hint}"
    );
}

#[test]
fn a_grep_that_is_no_definition_s_is_not_told() {
    let repo = repo();
    let session = Session::new();
    for command in [
        "grep -rn Cart src",
        "grep -rn 'class Cart.*' src",
        "grep -rnv 'class Cart' src",
        "echo 'class Cart'",
        "cat src/cart.ts",
    ] {
        let event = session.bash(repo.root(), command, CART_LINE);
        assert_eq!(session.hint(&event), None, "{command}");
    }
    let mut grep_tool = session.bash(repo.root(), "grep -rn 'class Cart' src", CART_LINE);
    grep_tool["tool_name"] = json!("Grep");
    assert_eq!(session.hint(&grep_tool), None, "not a Bash call");
    let hinted = session.bash(repo.root(), "grep -rn 'class Cart' src", CART_LINE);
    assert!(session.hint(&hinted).is_some(), "the cap was not spent");
}

#[test]
fn a_name_the_outlines_do_not_define_so_is_not_told() {
    let repo = repo();
    let session = Session::new();
    let unknown = session.bash(
        repo.root(),
        "grep -rn 'class Basket' src",
        "src/cart.ts:4:// class Basket was here\n",
    );
    assert_eq!(session.hint(&unknown), None, "only a comment names it");
    let prefix = session.bash(repo.root(), "grep -rn 'class Car' src", CART_LINE);
    assert_eq!(session.hint(&prefix), None, "only Cart is defined");
    let other_kind = session.bash(repo.root(), "grep -rn 'function Cart' src", CART_LINE);
    assert_eq!(session.hint(&other_kind), None, "Cart is a class");
    let method = session.bash(
        repo.root(),
        "grep -rn 'class total' src",
        "src/cart.ts:2:  total() { return 0; }\n",
    );
    assert_eq!(session.hint(&method), None, "total is a method");
}

#[test]
fn a_name_in_too_many_files_or_places_is_not_told() {
    let repo = repo();
    let session = Session::new();
    let files: Vec<String> = (0..=MOST_FILES).map(|n| format!("src/c{n}.ts")).collect();
    // Defined in one of them, only named in the others.
    repo.write(&files[0], "export class Cart {}\n");
    for file in &files[1..] {
        repo.write(file, "// class Cart {}\n");
    }
    let defined_twice = "export function sum() {}\nexport function sum() {}\n";
    let defined_more: String = (0..=MOST_PLACES)
        .map(|_| "export function sum() {}\n")
        .collect();
    repo.write("src/two.ts", defined_twice)
        .write("src/many.ts", &defined_more)
        .commit();
    let printed: String = files
        .iter()
        .map(|file| format!("{file}:1:class Cart {{}}\n"))
        .collect();
    let spread = session.bash(repo.root(), "grep -rn 'class Cart' src", &printed);
    assert_eq!(session.hint(&spread), None, "{} files", files.len());
    let many = session.bash(
        repo.root(),
        "grep -n 'function sum' src/many.ts",
        "1:export function sum() {}\n",
    );
    assert_eq!(session.hint(&many), None, "{} definitions", MOST_PLACES + 1);
    let two = session.bash(
        repo.root(),
        "grep -n 'function sum' src/two.ts",
        "1:export function sum() {}\n",
    );
    let hint = session.hint(&two).unwrap();
    assert!(
        hint.contains("src/two.ts:1 (function), src/two.ts:2 (function)"),
        "{hint}"
    );
}

#[test]
fn a_grep_that_printed_nothing_or_was_cut_short_is_not_told() {
    let repo = repo();
    let session = Session::new();
    let nothing = session.bash(repo.root(), "grep -rn 'class Cart' src", "");
    assert_eq!(session.hint(&nothing), None, "printed nothing");
    let mut interrupted = session.bash(repo.root(), "grep -rn 'class Cart' src", CART_LINE);
    interrupted["tool_response"]["interrupted"] = json!(true);
    assert_eq!(session.hint(&interrupted), None, "interrupted");
    let elsewhere = session.bash(
        repo.root(),
        "grep -rn 'class Cart' src",
        "README.md:1:the class Cart\n",
    );
    assert_eq!(session.hint(&elsewhere), None, "printed no source file");
}

#[test]
fn files_the_tools_would_not_answer_for_are_not_told() {
    let repo = repo();
    let other = TempRepo::new();
    other.write("src/cart.ts", CART).commit();
    repo.write(".gitignore", "gen/\n")
        .write("gen/cart.ts", CART)
        .write(
            "src/broken.ts",
            "export class Broken {}\nexport function f( {\n",
        )
        .write("src/notes.txt", "class Cart\n")
        .commit();
    let session = Session::new();
    for (command, printed, why) in [
        (
            format!("cd {} && grep -rn 'class Cart' src", other.root().display()),
            CART_LINE.to_owned(),
            "another repository",
        ),
        (
            "grep -rn 'class Cart' gen".into(),
            "gen/cart.ts:1:export class Cart {\n".into(),
            "ignored by git",
        ),
        (
            "grep -rn 'class Broken' src".into(),
            "src/broken.ts:1:export class Broken {\n".into(),
            "a parse error",
        ),
        (
            "grep -rn 'class Cart' src/notes.txt".into(),
            "class Cart\n".into(),
            "no outliner",
        ),
    ] {
        let event = session.bash(repo.root(), &command, &printed);
        assert_eq!(session.hint(&event), None, "{why}");
    }
    let mut no_cwd = session.bash(repo.root(), "grep -rn 'class Cart' src", CART_LINE);
    no_cwd.as_object_mut().unwrap().remove("cwd");
    assert_eq!(session.hint(&no_cwd), None, "no cwd");
    let hinted = session.bash(repo.root(), "grep -rn 'class Cart' src", CART_LINE);
    assert!(session.hint(&hinted).is_some(), "the cap was not spent");
}

#[test]
fn each_context_is_told_a_few_times_then_nothing() {
    let repo = repo();
    let session = Session::new();
    let event = session.bash(repo.root(), "grep -rn 'class Cart' src", CART_LINE);
    for n in 0..HINTS_PER_CONTEXT {
        assert!(session.hint(&event).is_some(), "hint {}", n + 1);
    }
    assert_eq!(session.hint(&event), None, "past the cap");
    let mut subagent = event.clone();
    subagent["agent_id"] = json!("a1");
    assert!(session.hint(&subagent).is_some(), "a subagent counts apart");
    let mut other = event.clone();
    other["transcript_path"] = json!(session.transcript("session-2"));
    assert!(
        session.hint(&other).is_some(),
        "another session counts apart"
    );
    let mut no_session = event;
    no_session
        .as_object_mut()
        .unwrap()
        .remove("transcript_path");
    assert_eq!(session.hint(&no_session), None, "nowhere to count");
}
