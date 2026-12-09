//! Antigravity's (agy) events: reshaped for the guards, answered in agy's
//! own shape, with a way past a refusal kept per conversation.

mod support;

use codeglance::hook::LONG_FILE_LINES;
use serde_json::{Value, json};
use std::path::Path;
use support::TempRepo;
use support::hook_run::{hook_at_home, refused, source};

/// What the hook prints for `event`, in a home of its own.
fn hook(event: &Value) -> String {
    let home = tempfile::tempdir().unwrap();
    hook_at_home(event, home.path())
}

/// A repository with a class to grep for.
fn cart() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(
        "libs/cart/src/cart.ts",
        "export class Cart {\n  total() {\n    return 1;\n  }\n}\n",
    )
    .commit();
    repo
}

/// What the hook prints for an agy call in a home of its own.
fn agy_pre_tool_use(cwd: &Path, name: &str, args: Value) -> String {
    let home = tempfile::tempdir().unwrap();
    agy_at_home(cwd, name, args, "c1", home.path())
}

fn agy_at_home(cwd: &Path, name: &str, args: Value, conversation: &str, home: &Path) -> String {
    hook_at_home(
        &json!({
            "conversationId": conversation,
            "workspacePaths": [cwd],
            "transcriptPath": "/tmp/t.jsonl",
            "hookEventName": "PreToolUse",
            "cwd": cwd,
            "toolCall": { "id": "toolu_01", "name": name, "args": args },
            "stepIdx": 1,
        }),
        home,
    )
}

/// The reason Claude Code's `PreToolUse` event of `tool` is refused with,
/// in a session and a home of its own, as agy's conversation has one.
fn refused_in_session(tool: &str, cwd: &Path, input: Value) -> Option<String> {
    let home = tempfile::tempdir().unwrap();
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": tool, "cwd": cwd,
        "tool_input": input, "transcript_path": home.path().join("p/s.jsonl")});
    refused(&hook_at_home(&event, home.path()))
}

/// The reason, when an Antigravity hook event was denied.
fn agy_denied(out: &str) -> Option<String> {
    if out.is_empty() {
        return None;
    }
    let answer: Value = serde_json::from_str(out).unwrap();
    assert_eq!(answer["decision"], "deny");
    assert!(
        answer.get("hookSpecificOutput").is_none(),
        "agy answers with top-level decision, not hookSpecificOutput: {answer}"
    );
    Some(answer["reason"].as_str().unwrap().to_owned())
}

#[test]
fn agy_view_file_and_read_file_refuse_long_files_and_allow_small_ranges() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let file = repo.root().join("src/long.ts");
    let claude_reason =
        refused_in_session("Read", repo.root(), json!({"file_path": file})).unwrap();

    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file }),
        )),
        Some(claude_reason.clone()),
    );
    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "read_file",
            json!({ "Path": file }),
        )),
        Some(claude_reason.clone()),
    );
    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "TargetFile": file }),
        )),
        Some(claude_reason),
    );
    assert_eq!(
        agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": 1, "EndLine": 20 }),
        ),
        "",
        "small range prints nothing, never allow"
    );
    assert!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": 1, "EndLine": LONG_FILE_LINES + 1 }),
        ))
        .is_some(),
        "range covering most of a long file is denied"
    );
    assert_eq!(
        agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": 20, "EndLine": 10 }),
        ),
        "",
        "inverted line range prints nothing and never panics"
    );
    assert!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": 1 }),
        ))
        .is_some(),
        "StartLine near top without EndLine is denied"
    );
    assert_eq!(
        agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "StartLine": LONG_FILE_LINES - 10 }),
        ),
        "",
        "StartLine near end without EndLine prints nothing"
    );
    assert_eq!(
        agy_pre_tool_use(
            repo.root(),
            "view_file",
            json!({ "AbsolutePath": file, "EndLine": 20 }),
        ),
        "",
        "EndLine only covering a small prefix prints nothing"
    );
}

#[test]
fn agy_run_command_applies_read_and_grep_guards_and_prints_nothing_otherwise() {
    let repo = cart();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));

    let claude_cat =
        refused_in_session("Bash", repo.root(), json!({"command": "cat src/long.ts"})).unwrap();
    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "run_command",
            json!({ "CommandLine": "cat src/long.ts" }),
        )),
        Some(claude_cat),
    );

    let grep_cmd = r#"grep -rn "export class Cart" libs"#;
    let claude_grep =
        refused_in_session("Bash", repo.root(), json!({"command": grep_cmd})).unwrap();
    assert_eq!(
        agy_denied(&agy_pre_tool_use(
            repo.root(),
            "run_command",
            json!({ "CommandLine": grep_cmd }),
        )),
        Some(claude_grep),
    );

    assert_eq!(
        agy_pre_tool_use(repo.root(), "run_command", json!({ "CommandLine": "ls" })),
        "",
        "non-refused command prints nothing"
    );
}

#[test]
fn agy_a_refused_call_made_again_runs_once_in_its_own_conversation() {
    let repo = cart();
    let home = tempfile::tempdir().unwrap();
    let grep = json!({ "CommandLine": r#"grep -rn "export class Cart" libs"# });
    let call = |conversation: &str| {
        agy_at_home(
            repo.root(),
            "run_command",
            grep.clone(),
            conversation,
            home.path(),
        )
    };
    let first = agy_denied(&call("c1")).expect("refused");
    assert!(first.contains("make this same call again"), "{first}");
    assert_eq!(call("c1"), "", "made again, it runs");
    assert!(agy_denied(&call("c1")).is_some(), "the way past is used up");
    assert!(
        agy_denied(&call("c1")).is_none(),
        "refused again, then made again"
    );
    assert!(
        agy_denied(&call("c2")).is_some(),
        "another conversation has its own"
    );
    assert!(agy_denied(&call("../../escape")).is_some());
    assert_eq!(call("../../escape"), "");
    let sessions = home.path().join(".cache/codeglance/sessions");
    let names: Vec<String> = std::fs::read_dir(&sessions)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(
        names.iter().all(|name| name.starts_with("agy-")),
        "{names:?}"
    );
    assert!(!home.path().join(".cache/escape").exists());
}

#[test]
fn agy_run_command_runs_in_its_own_cwd() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1))
        .commit();
    let cat = |cwd: Option<&Path>| {
        let mut args = json!({ "CommandLine": "cat long.ts" });
        if let Some(cwd) = cwd {
            args["Cwd"] = json!(cwd);
        }
        agy_pre_tool_use(repo.root(), "run_command", args)
    };
    assert!(
        agy_denied(&cat(Some(&repo.root().join("src")))).is_some(),
        "read in its Cwd"
    );
    assert_eq!(
        cat(None),
        "",
        "no Cwd: the event's, which holds no such file"
    );
    let odd = json!({ "CommandLine": "cat src/long.ts", "Cwd": 42 });
    let odd = agy_pre_tool_use(repo.root(), "run_command", odd);
    assert!(
        agy_denied(&odd).is_some(),
        "a Cwd that is no path: the event's"
    );
}

/// A command's `Cwd` is the model's to choose: one in another repository
/// than the conversation's is never judged, so its files are not shown.
#[test]
fn agy_run_command_in_another_repository_prints_nothing() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1))
        .commit();
    let here = TempRepo::new();
    let args = json!({ "CommandLine": "cat src/long.ts", "Cwd": repo.root() });
    assert_eq!(
        agy_pre_tool_use(here.root(), "run_command", args.clone()),
        ""
    );
    let nowhere = tempfile::tempdir().unwrap();
    assert_eq!(
        agy_pre_tool_use(nowhere.path(), "run_command", args.clone()),
        ""
    );
    assert!(agy_denied(&agy_pre_tool_use(repo.root(), "run_command", args)).is_some());
}

#[test]
fn agy_unknown_tool_other_event_or_malformed_tool_call_prints_nothing() {
    assert_eq!(
        agy_pre_tool_use(
            Path::new("/"),
            "write_file",
            json!({ "AbsolutePath": "/a.ts" }),
        ),
        "",
    );
    assert_eq!(
        hook(&json!({
            "hookEventName": "PreInvocation",
            "cwd": "/",
            "toolCall": { "name": "view_file", "args": { "AbsolutePath": "/a.ts" } },
        })),
        "",
    );
    assert_eq!(
        hook(&json!({ "hookEventName": "SessionStart", "cwd": "/" })),
        "",
    );
    for malformed in [
        json!({ "hookEventName": "PreToolUse", "cwd": "/" }),
        json!({ "hookEventName": "PreToolUse", "toolCall": "bad" }),
        json!({ "hookEventName": "PreToolUse", "toolCall": { "name": "view_file" } }),
        json!({ "hookEventName": "PreToolUse", "toolCall": { "name": "view_file", "args": {} } }),
        json!({ "hookEventName": "PreToolUse", "toolCall": { "name": "run_command", "args": {} } }),
        json!({ "hookEventName": 42 }),
    ] {
        assert_eq!(hook(&malformed), "", "{malformed}");
    }
}
