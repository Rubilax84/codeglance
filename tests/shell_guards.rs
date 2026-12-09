//! The guards in the shell: a long source file printed whole, or a grep
//! for where a name is defined, is refused in Claude Code's `Bash` and in
//! Antigravity's `run_command` alike; whatever else a command does runs.

mod support;

use codeglance::hook::LONG_FILE_LINES;
use serde_json::{Value, json};
use std::path::Path;
use support::TempRepo;
use support::hook_run::{hook_at_home, refused, source};

/// A repository with a long and a short source file, a class to grep
/// for, and long files that are not source.
fn repo() -> TempRepo {
    let repo = TempRepo::new();
    let long_text = "a line of text\n".repeat(LONG_FILE_LINES + 1);
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1))
        .write("src/short.ts", &source(LONG_FILE_LINES - 1))
        .write(
            "src/cart.ts",
            "export class Cart {\n  total() {\n    return 1;\n  }\n}\n",
        )
        .write(
            "i18n/en.json",
            &format!(
                "{{\n{}  \"cart.total\": \"Total\"\n}}\n",
                "  \"k\": \"v\",\n".repeat(LONG_FILE_LINES)
            ),
        )
        .write("docs/guide.md", &format!("# Guide\n{long_text}"))
        .write("notes.txt", &long_text)
        .write("server.log", &long_text)
        .write("run.output", &long_text)
        .write("config.toml", &"a = 1\n".repeat(LONG_FILE_LINES + 1))
        .write("page.html", &"<p>x</p>\n".repeat(LONG_FILE_LINES + 1))
        .commit();
    repo
}

/// The reason Claude Code's `Bash` call of `command` is refused with, in a
/// session and a home of its own.
fn bash(cwd: &Path, command: &str) -> Option<String> {
    let home = tempfile::tempdir().unwrap();
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": cwd,
        "tool_input": {"command": command},
        "transcript_path": home.path().join("p/s.jsonl")});
    refused(&hook_at_home(&event, home.path()))
}

/// The reason Antigravity's `run_command` of `command` is denied with.
fn run_command(cwd: &Path, command: &str) -> Option<String> {
    let home = tempfile::tempdir().unwrap();
    let out = hook_at_home(
        &json!({
            "conversationId": "c1",
            "hookEventName": "PreToolUse",
            "cwd": cwd,
            "toolCall": { "id": "t1", "name": "run_command",
                "args": { "CommandLine": command, "Cwd": cwd } },
        }),
        home.path(),
    );
    if out.is_empty() {
        return None;
    }
    let answer: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(answer["decision"], "deny", "{answer}");
    Some(answer["reason"].as_str().unwrap().to_owned())
}

/// Each command refused in both shells, with what its refusal names.
#[test]
fn a_long_source_read_whole_or_a_definition_grep_is_refused_in_both_shells() {
    let repo = repo();
    let outline = ["map_file", "codeglance file src/long.ts"];
    let definitions = ["src/cart.ts", "class", "codeglance read Cart"];
    for (command, names) in [
        ("cat src/long.ts", &outline[..]),
        ("cat -n src/long.ts 2>/dev/null", &outline[..]),
        ("cd src && cat long.ts", &outline[..]),
        ("head -n 1000 src/long.ts", &outline[..]),
        ("head -9999 src/long.ts", &outline[..]),
        ("tail -n +1 src/long.ts", &outline[..]),
        ("sed -n 1,999p src/long.ts", &outline[..]),
        ("grep -rn 'class Cart' src", &definitions[..]),
        ("rg -n 'class Cart' src", &definitions[..]),
        (
            "grep -rn \"class Cart\" --include='*.ts' .",
            &definitions[..],
        ),
    ] {
        for (shell, reason) in [
            ("Bash", bash(repo.root(), command)),
            ("run_command", run_command(repo.root(), command)),
        ] {
            let reason = reason.unwrap_or_else(|| panic!("{shell} ran `{command}`"));
            for name in names {
                assert!(reason.contains(name), "{shell} `{command}`: {reason}");
            }
        }
    }
}

/// Each command runs in both shells: it writes, filters, reads text that
/// is not source, a short file or a range, or greps for text.
#[test]
fn what_is_not_a_whole_source_read_nor_a_definition_grep_runs_in_both_shells() {
    let repo = repo();
    for command in [
        "cat > src/new.ts <<'EOF'\nexport class Cart {}\nEOF",
        "cat <<'EOF'\ncat src/long.ts\nEOF",
        "python3 - <<'EOF'\nprint(open('src/long.ts').read())\nEOF",
        "cat src/long.ts > /dev/null",
        "cat src/long.ts | grep c1",
        "git diff | grep 'class Cart'",
        "git log -p | rg 'class Cart'",
        "cat i18n/en.json",
        "cat docs/guide.md",
        "cat notes.txt",
        "cat server.log",
        "cat run.output",
        "cat config.toml",
        "cat page.html",
        "cat src/short.ts",
        "head src/long.ts",
        "head -n 40 src/long.ts",
        "tail src/long.ts",
        "tail -n 30 src/long.ts",
        "tail -f server.log",
        "sed -n 1,40p src/long.ts",
        "sed -n '100,140p' src/long.ts",
        "grep -rn 'the total of the cart' src",
        "grep -rn 'Cart.*total(' src",
        "rg -n 'cart\\.total' i18n",
        "grep -rn '\"cart.total\"' i18n src",
        "grep -rn Cart src",
        "grep -rn 'class Cart' docs",
        "grep -rn 'class Nothing' src",
        "grep -rni 'class cart' src",
    ] {
        assert_eq!(bash(repo.root(), command), None, "Bash `{command}`");
        assert_eq!(
            run_command(repo.root(), command),
            None,
            "run_command `{command}`"
        );
    }
}

/// The reason agy's `read_file` of `file` is denied with.
fn read_file(cwd: &Path, file: &Path) -> Option<String> {
    let home = tempfile::tempdir().unwrap();
    let out = hook_at_home(
        &json!({
            "conversationId": "c1",
            "hookEventName": "PreToolUse",
            "cwd": cwd,
            "toolCall": { "id": "t1", "name": "read_file", "args": { "AbsolutePath": file } },
        }),
        home.path(),
    );
    let answer: Value = serde_json::from_str(&out).ok()?;
    Some(answer["reason"].as_str()?.to_owned())
}

/// The reason Claude Code's Read of `file` is refused with.
fn read(cwd: &Path, file: &Path) -> Option<String> {
    let home = tempfile::tempdir().unwrap();
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": cwd,
        "tool_input": {"file_path": file},
        "transcript_path": home.path().join("p/s.jsonl")});
    refused(&hook_at_home(&event, home.path()))
}

#[test]
fn every_refusal_names_the_ready_call_with_its_arguments() {
    let repo = repo();
    let long = repo.root().join("src/long.ts");
    let outline = [
        "`map_file path=\"src/long.ts\"`",
        "`codeglance file src/long.ts`",
        "`sed -n <first>,<last>p src/long.ts`",
    ];
    for (kind, reason) in [
        ("Read", read(repo.root(), &long)),
        ("read_file", read_file(repo.root(), &long)),
        ("cat", bash(repo.root(), "cat src/long.ts")),
        (
            "run_command cat",
            run_command(repo.root(), "cat src/long.ts"),
        ),
    ] {
        let reason = reason.unwrap_or_else(|| panic!("{kind} ran"));
        for call in outline {
            assert!(reason.contains(call), "{kind} names {call}: {reason}");
        }
    }
    for (command, calls) in [
        (
            "grep -rn 'class Cart' src",
            ["`read_symbol name=\"Cart\"`", "`codeglance read Cart`"],
        ),
        (
            "rg -n 'class Cart' src/cart.ts",
            [
                "`read_symbol name=\"Cart\" target=\"src/cart.ts\"`",
                "`codeglance read Cart --in src/cart.ts`",
            ],
        ),
    ] {
        for (shell, reason) in [
            ("Bash", bash(repo.root(), command)),
            ("run_command", run_command(repo.root(), command)),
        ] {
            let reason = reason.unwrap_or_else(|| panic!("{shell} ran `{command}`"));
            for call in calls {
                assert!(
                    reason.contains(call),
                    "{shell} `{command}` names {call}: {reason}"
                );
            }
        }
    }
}
