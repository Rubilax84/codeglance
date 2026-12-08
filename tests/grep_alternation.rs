//! A grep for several definitions at once (`fn a\|fn b`, `-e` twice) is
//! answered like each of them alone; one choice that is text lets it run.

mod support;

use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use support::TempRepo;

/// The reason the hook refused the Bash `command` with, if it did.
fn refused(cwd: &Path, command: &str) -> Option<String> {
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": cwd,
        "tool_input": {"command": command}});
    let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(event.to_string().as_bytes()).unwrap();
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "a hook never fails the call");
    let out = String::from_utf8(out.stdout).unwrap();
    if out.is_empty() {
        return None;
    }
    let answer: Value = serde_json::from_str(&out).unwrap();
    let decision = &answer["hookSpecificOutput"];
    assert_eq!(decision["permissionDecision"], "deny");
    Some(
        decision["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}

fn repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(
        "src/lib.rs",
        "pub fn tool_input() -> u32 {\n    1\n}\n\npub fn input_text() -> u32 {\n    2\n}\n",
    )
    .commit();
    repo
}

#[test]
fn every_form_of_an_alternation_of_definitions_is_refused_naming_each() {
    let repo = repo();
    for command in [
        r#"grep -rn "fn tool_input\|fn input_text" src"#,
        r#"grep -rnE "fn (tool_input|input_text)" src"#,
        r#"grep -rnE "fn tool_input|fn input_text" src"#,
        r#"rg "fn tool_input|fn input_text" src"#,
        r#"grep -rn -e "fn tool_input" -e "fn input_text" src"#,
        r#"rg -e "fn tool_input" -e "fn input_text" src"#,
    ] {
        let reason = refused(repo.root(), command).unwrap_or_else(|| panic!("{command}"));
        assert!(
            reason.starts_with(
                "codeglance knows where `tool_input`, `input_text` are defined under src,"
            ),
            "{command}: {reason}"
        );
        assert!(
            reason.contains("src/lib.rs:1  function  tool_input\n")
                && reason.contains("src/lib.rs:5  function  input_text\n"),
            "{command}: {reason}"
        );
        assert!(
            reason.contains("`codeglance read tool_input`, `codeglance read input_text`"),
            "{reason}"
        );
    }
}

#[test]
fn an_alternation_with_text_in_it_or_a_name_nothing_defines_runs() {
    let repo = repo();
    for (command, why) in [
        (
            r#"grep -rn "fn tool_input\|input_text" src"#,
            "text in a branch",
        ),
        (
            r#"grep -rnE "fn tool_input|todo" src"#,
            "text in a branch, -E",
        ),
        (r#"rg -e "fn tool_input" -e "TODO" src"#, "text in a -e"),
        (
            r#"grep -rnE "fn tool_input|const x = 1" src"#,
            "a value assigned",
        ),
        (
            r#"grep -rn "fn tool_input\|fn gone" src"#,
            "a name defined nowhere",
        ),
        (
            r#"grep -rn "fn tool_input[|]" src"#,
            "a pipe in a class of characters",
        ),
    ] {
        assert_eq!(refused(repo.root(), command), None, "{why}: {command}");
    }
}
