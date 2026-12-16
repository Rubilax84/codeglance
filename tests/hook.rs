mod support;

use codeglance::hook::{
    LONG_FILE_LINES, MOST_OF_A_FILE_PERCENT, OUTLINE_MAX_LINES, TOGETHER_LINES,
};
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use support::TempRepo;
use support::hook_run::{hook_at_home, refused, source};

/// What the hook prints for `event`, after checking it exits 0.
fn hook(event: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "a hook never fails the call");
    String::from_utf8(out.stdout).unwrap()
}

/// A Read by a session standing in the repository that holds `path`, or
/// at `/` outside every one.
fn read(path: &Path, extra: Value) -> String {
    let mut input = json!({"file_path": path});
    input
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let cwd = session_cwd(path);
    hook(&json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": cwd, "tool_input": input}).to_string())
}

fn session_cwd(path: &Path) -> &Path {
    path.ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(Path::new("/"))
}

fn bash(cwd: &Path, command: &str) -> String {
    hook(&json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": cwd, "tool_input": {"command": command}}).to_string())
}

#[test]
fn a_long_source_file_read_whole_is_refused_with_its_outline_as_the_way_in() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let reason = refused(&read(&repo.root().join("src/long.ts"), json!({}))).unwrap();
    let first = format!("src/long.ts is {} lines.", LONG_FILE_LINES + 1);
    assert!(reason.starts_with(&first), "{reason}");
    assert!(reason.contains("map_file"), "{reason}");
    assert!(reason.contains("`codeglance file src/long.ts`"), "{reason}");
    assert!(reason.contains("offset and limit"), "{reason}");
    assert!(!reason.contains("the rest of the command"), "{reason}");
}

/// The lines of the long file the two tests below read, and the fewest of
/// them a range takes to take most of it.
const LONG_ONE: usize = LONG_FILE_LINES + 50;
const MOST: usize = LONG_ONE * MOST_OF_A_FILE_PERCENT / 100;

#[test]
fn a_file_up_to_the_limit_or_a_range_over_a_part_of_it_runs() {
    let repo = TempRepo::new();
    repo.write("short.ts", &source(LONG_FILE_LINES))
        .write("long.ts", &source(LONG_ONE));
    let long = repo.root().join("long.ts");
    assert_eq!(
        refused(&read(&repo.root().join("short.ts"), json!({}))),
        None,
        "up to the limit"
    );
    assert_eq!(
        refused(&read(&long, json!({"offset": 120, "limit": 40}))),
        None
    );
    assert_eq!(
        refused(&read(&long, json!({"limit": MOST - 1}))),
        None,
        "leaves more than a fifth unread"
    );
    assert_eq!(
        refused(&read(&long, json!({"offset": LONG_ONE - MOST + 2}))),
        None,
        "the rest is one line short of most"
    );
    let sed = format!("sed -n 1,{}p long.ts", MOST - 1);
    assert_eq!(refused(&bash(repo.root(), &sed)), None);
}

/// An agent refused once reads the file through a range that covers it:
/// that is the same read, so it is refused the same way.
#[test]
fn a_range_over_most_of_a_long_file_is_refused_like_a_whole_read() {
    let repo = TempRepo::new();
    repo.write("long.ts", &source(LONG_ONE));
    let long = repo.root().join("long.ts");
    assert_eq!(
        MOST * 100,
        LONG_ONE * MOST_OF_A_FILE_PERCENT,
        "an exact edge"
    );
    let of = |first: usize, last: usize| {
        format!("lines {first}-{last} of long.ts are most of its {LONG_ONE} lines.")
    };
    let reason = refused(&read(&long, json!({"offset": 1, "limit": LONG_ONE}))).unwrap();
    assert!(reason.starts_with(&of(1, LONG_ONE)), "{reason}");
    assert!(reason.contains("`codeglance file long.ts`"), "{reason}");
    let reason = refused(&read(&long, json!({"limit": MOST}))).unwrap();
    assert!(reason.starts_with(&of(1, MOST)), "{reason}");
    let from = LONG_ONE - MOST + 1;
    let reason = refused(&read(&long, json!({"offset": from}))).unwrap();
    assert!(reason.starts_with(&of(from, LONG_ONE)), "{reason}");
    let reason = refused(&read(&long, json!({"offset": 30, "limit": 9999}))).unwrap();
    assert!(
        reason.starts_with(&format!("lines 30-{LONG_ONE} of long.ts")),
        "{reason}"
    );
    let reason = refused(&read(&long, json!({"limit": LONG_ONE}))).unwrap();
    assert!(
        reason.starts_with(&format!("lines 1-{LONG_ONE} of long.ts")),
        "{reason}"
    );
    let command = format!("sed -n 1,{MOST}p long.ts");
    let reason = refused(&bash(repo.root(), &command)).unwrap();
    assert!(reason.starts_with(&of(1, MOST)), "{reason}");
    assert!(!reason.contains("other files"), "{reason}");
}

/// A file the size the old limit refused most often, 236 lines (the median
/// of the files refused in two days of agents' transcripts), reads as
/// asked: refused, it cost one more response, more than its lines.
#[test]
fn a_file_of_the_size_most_often_refused_before_runs() {
    let repo = TempRepo::new();
    repo.write("median.ts", &source(236))
        .write("big.ts", &source(401));
    assert_eq!(
        refused(&read(&repo.root().join("median.ts"), json!({}))),
        None
    );
    assert_eq!(refused(&bash(repo.root(), "cat median.ts")), None);
    assert!(
        refused(&bash(repo.root(), "cat big.ts")).is_some(),
        "past 400"
    );
}

/// A range over most of a file up to the limit runs: the outline would
/// cost the agent one more response for what a read of it costs.
#[test]
fn a_range_over_most_of_a_file_up_to_the_limit_runs() {
    let repo = TempRepo::new();
    repo.write("short.ts", &source(LONG_FILE_LINES));
    let short = repo.root().join("short.ts");
    for input in [json!({"limit": LONG_FILE_LINES}), json!({"offset": 2})] {
        assert_eq!(refused(&read(&short, input.clone())), None, "{input}");
    }
    let sed = format!("sed -n 1,{LONG_FILE_LINES}p short.ts");
    assert_eq!(refused(&bash(repo.root(), &sed)), None);
}

#[test]
fn only_files_codeglance_outlines_are_refused() {
    let repo = TempRepo::new();
    let long = source(LONG_FILE_LINES * 2);
    let python: String = (0..LONG_FILE_LINES * 2)
        .map(|n| format!("C{n} = {n}\n"))
        .collect();
    repo.write("a.rb", &long)
        .write("a.md", &long)
        .write("a.py", &python)
        .write("a.mjs", &long)
        .write("a.tsx", &long);
    assert_eq!(refused(&read(&repo.root().join("a.rb"), json!({}))), None);
    assert_eq!(refused(&read(&repo.root().join("a.md"), json!({}))), None);
    assert!(refused(&read(&repo.root().join("a.py"), json!({}))).is_some());
    assert!(refused(&read(&repo.root().join("a.mjs"), json!({}))).is_some());
    assert!(refused(&read(&repo.root().join("a.tsx"), json!({}))).is_some());
}

#[test]
fn a_file_map_file_would_not_outline_runs() {
    let repo = TempRepo::new();
    repo.write(".gitignore", "dist/\n")
        .write("dist/bundle.js", &source(LONG_FILE_LINES * 2))
        .write("big.js", &"x".repeat(1024 * 1024 + 1).replace("xx", "x\n"));
    assert_eq!(
        refused(&read(&repo.root().join("dist/bundle.js"), json!({}))),
        None,
        "ignored"
    );
    assert_eq!(
        refused(&read(&repo.root().join("big.js"), json!({}))),
        None,
        "past 1 MiB"
    );
    assert_eq!(
        refused(&read(&repo.root().join("missing.ts"), json!({}))),
        None
    );
    assert_eq!(refused(&read(repo.root(), json!({}))), None, "a directory");
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("a.ts"), source(LONG_FILE_LINES * 2)).unwrap();
    assert_eq!(
        refused(&read(&outside.path().join("a.ts"), json!({}))),
        None,
        "no git"
    );
}

#[test]
fn a_relative_path_or_a_symlinked_root_is_judged_from_the_real_file() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let relative = hook(
        &json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": repo.root().join("src"), "tool_input": {"file_path": "long.ts"}})
            .to_string(),
    );
    assert!(refused(&relative).unwrap().starts_with("src/long.ts is"));
    let aliased = read(&repo.made_at().join("src/long.ts"), json!({}));
    assert!(refused(&aliased).unwrap().starts_with("src/long.ts is"));
}

/// map_file never follows a link, so a link to a file outside the
/// repository is no way in.
#[cfg(unix)]
#[test]
fn a_link_is_judged_by_the_file_it_points_to() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("long.ts");
    std::fs::write(&target, source(LONG_FILE_LINES + 1)).unwrap();
    std::os::unix::fs::symlink(&target, repo.root().join("out.ts")).unwrap();
    std::os::unix::fs::symlink(repo.root().join("src/long.ts"), repo.root().join("in.ts")).unwrap();
    assert_eq!(refused(&read(&repo.root().join("out.ts"), json!({}))), None);
    let inside = refused(&read(&repo.root().join("in.ts"), json!({}))).unwrap();
    assert!(inside.starts_with("src/long.ts is"), "{inside}");
}

#[test]
fn a_plain_cat_is_refused_like_a_read_and_anything_more_runs() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let reason = refused(&bash(repo.root(), "cat src/long.ts")).unwrap();
    assert!(
        reason.contains("`codeglance read <name> <name>` in Bash."),
        "nothing else to read again: {reason}"
    );
    assert!(refused(&bash(repo.root(), "cd src && cat long.ts")).is_some());
    assert_eq!(
        refused(&bash(repo.root(), "cat src/long.ts | head -20")),
        None
    );
    assert_eq!(
        refused(&bash(repo.root(), "sed -n 1,20p src/long.ts")),
        None
    );
}

#[test]
fn another_tool_or_input_that_is_not_an_event_runs() {
    let repo = TempRepo::new();
    repo.write("long.ts", &source(LONG_FILE_LINES + 1));
    let grep = json!({"hook_event_name": "PreToolUse", "tool_name": "Grep", "cwd": repo.root(), "tool_input": {"path": repo.root().join("long.ts")}});
    assert_eq!(hook(&grep.to_string()), "");
    assert_eq!(hook("not json"), "");
    assert_eq!(hook(""), "");
    assert_eq!(hook("{}"), "");
    let unnamed = json!({"tool_name": "Read", "cwd": "/", "tool_input": {"file_path": repo.root().join("long.ts")}});
    assert_eq!(hook(&unnamed.to_string()), "", "an event without its name");
    let other = json!({"hook_event_name": "PostToolUse", "tool_name": "Read", "cwd": "/", "tool_input": {"file_path": repo.root().join("long.ts")}});
    assert_eq!(hook(&other.to_string()), "", "another event");
}

/// Agents chain their reads into one call: a call of nothing but reads
/// and `cd`s is judged by every file it reads, and the refusal tells the
/// agent to read the others on their own.
#[test]
fn a_long_file_cat_in_a_command_of_reads_is_refused_by_name() {
    let repo = TempRepo::new();
    repo.write("REVIEW.md", &source(LONG_FILE_LINES * 2))
        .write("src/short.ts", &source(10))
        .write("src/long.ts", &source(LONG_FILE_LINES + 1))
        .write("src/lib/other.ts", &source(LONG_FILE_LINES + 9));
    let reason = refused(&bash(
        repo.root(),
        "cat REVIEW.md; cd src && cat short.ts long.ts",
    ))
    .unwrap();
    let first = format!("src/long.ts is {} lines", LONG_FILE_LINES + 1);
    assert!(reason.starts_with(&format!("{first}.")), "{reason}");
    assert!(
        reason.contains("in Bash, and read the other files on their own."),
        "{reason}"
    );
    let reason = refused(&bash(
        repo.root(),
        "cd src; cat long.ts; cd lib && cat other.ts",
    ))
    .unwrap();
    let both = format!(
        "{first}, src/lib/other.ts is {} lines.",
        LONG_FILE_LINES + 9
    );
    assert!(reason.starts_with(&both), "{reason}");
    assert!(reason.contains("`codeglance file src/long.ts`"), "{reason}");
    assert!(
        !reason.contains("\n\n"),
        "several long files refused together carry no outline: {reason}"
    );
    assert!(
        !reason.contains("other files"),
        "nothing else is read: {reason}"
    );
    assert_eq!(
        refused(&bash(
            repo.root(),
            "cat REVIEW.md src/short.ts; sed -n 1,40p src/long.ts"
        )),
        None
    );
}

/// A refusal of a read among other commands would have the agent send the
/// rest again, one more response that reads the whole context: it runs,
/// as a pipeline does, whose read the pipe filters or adds to.
#[test]
fn a_long_file_read_among_other_commands_or_in_a_pipeline_runs() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    for command in [
        "ls src && cat src/long.ts && git status",
        "cat src/long.ts; echo done",
        "git status; sed -n 1,999p src/long.ts",
        "cat src/long.ts | head -n 999",
        "git log -1 | cat src/long.ts",
    ] {
        assert_eq!(refused(&bash(repo.root(), command)), None, "{command}");
    }
}

/// Every command that prints a long source file whole is refused with the
/// answer a Read gets; a bounded read, a pipe, a redirect, a short file or
/// one that is not source runs as asked.
#[test]
fn a_pager_or_a_whole_sed_of_a_long_file_is_refused_like_a_read_and_a_bounded_one_runs() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1))
        .write("src/short.ts", &source(LONG_FILE_LINES))
        .write("notes.txt", &source(LONG_FILE_LINES * 2));
    let as_read = refused(&read(&repo.root().join("src/long.ts"), json!({}))).unwrap();
    for command in [
        "cat src/long.ts",
        "less src/long.ts",
        "more src/long.ts",
        "bat src/long.ts",
        "bat -p src/long.ts",
        "sed -n p src/long.ts",
        "sed '' src/long.ts",
        "cd src && less long.ts",
    ] {
        let reason = refused(&bash(repo.root(), command));
        assert_eq!(reason.as_deref(), Some(as_read.as_str()), "{command}");
    }
    for command in [
        "sed -n 10,80p src/long.ts",
        "head -n 50 src/long.ts",
        "head src/long.ts",
        "tail -n 20 src/long.ts",
        "tail src/long.ts",
        "grep -n const src/long.ts",
        "awk '/c1/' src/long.ts",
        "cat src/long.ts | wc -l",
        "cat src/long.ts | grep c1",
        "less src/long.ts | wc -l",
        "cat src/long.ts > /tmp/copy.ts",
        "bat src/long.ts > copy.ts",
        "sed 's/a/b/' src/long.ts",
        "bat -r 1:40 src/long.ts",
        "less src/short.ts",
        "bat notes.txt",
        "cat src/gone.ts",
    ] {
        assert_eq!(refused(&bash(repo.root(), command)), None, "{command}");
    }
}

#[test]
fn a_single_file_refusal_carries_its_outline_as_file_prints_it() {
    let repo = TempRepo::new();
    let mut body = String::from("export class Cart {\n  total() {\n    return 1;\n  }\n}\n");
    for n in 0..LONG_FILE_LINES {
        body.push_str(&format!("// line {n}\n"));
    }
    body.push_str("export function checkout() {}\n");
    repo.write("src/cart.ts", &body).commit();

    let printed = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["file", "src/cart.ts"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(printed.status.success());
    let expected_outline = String::from_utf8(printed.stdout).unwrap();
    let expected_outline = expected_outline.trim_end();

    let reason = refused(&read(&repo.root().join("src/cart.ts"), json!({}))).unwrap();
    let (message, outline) = reason.split_once("\n\n").expect("outline appended");
    assert!(
        message.starts_with(&format!("src/cart.ts is {} lines.", LONG_FILE_LINES + 6)),
        "{message}"
    );
    assert!(
        message.ends_with("`codeglance read <name> <name>` in Bash."),
        "{message}"
    );
    assert_eq!(outline, expected_outline);

    let bash_reason = refused(&bash(repo.root(), "cat src/cart.ts")).unwrap();
    let (bash_message, bash_outline) = bash_reason.split_once("\n\n").expect("outline in Bash too");
    assert!(
        bash_message.ends_with("`codeglance read <name> <name>` in Bash."),
        "{bash_message}"
    );
    assert_eq!(bash_outline, expected_outline);
}

#[test]
fn a_long_outline_in_a_refusal_is_capped_with_the_count_left_out() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let mut exact = source(OUTLINE_MAX_LINES - 1);
    exact.push_str(&"// pad\n".repeat(LONG_FILE_LINES));
    repo.write("src/exact.ts", &exact);
    let mut one_over = source(OUTLINE_MAX_LINES);
    one_over.push_str(&"// pad\n".repeat(LONG_FILE_LINES));
    repo.write("src/one_over.ts", &one_over);

    let reason = refused(&read(&repo.root().join("src/long.ts"), json!({}))).unwrap();
    let (_, outline) = reason.split_once("\n\n").expect("outline appended");
    let lines: Vec<&str> = outline.lines().collect();
    let left = (LONG_FILE_LINES + 2) - OUTLINE_MAX_LINES;
    assert_eq!(lines.len(), OUTLINE_MAX_LINES + 1, "{outline}");
    assert_eq!(lines[0], "export const c0 L1-1");
    assert_eq!(
        lines[OUTLINE_MAX_LINES - 1],
        format!(
            "export const c{} L{n}-{n}",
            OUTLINE_MAX_LINES - 1,
            n = OUTLINE_MAX_LINES
        )
    );
    assert_eq!(
        lines[OUTLINE_MAX_LINES],
        format!("… {left} more lines: `codeglance file src/long.ts` prints all of it")
    );

    let exact_reason = refused(&read(&repo.root().join("src/exact.ts"), json!({}))).unwrap();
    let (_, exact_outline) = exact_reason.split_once("\n\n").expect("outline appended");
    let exact_lines: Vec<&str> = exact_outline.lines().collect();
    assert_eq!(exact_lines.len(), OUTLINE_MAX_LINES, "{exact_outline}");
    assert!(
        !exact_outline.contains("prints all of it"),
        "at the cap nothing is left out: {exact_outline}"
    );

    let over_reason = refused(&read(&repo.root().join("src/one_over.ts"), json!({}))).unwrap();
    let (_, over_outline) = over_reason.split_once("\n\n").expect("outline appended");
    let over_lines: Vec<&str> = over_outline.lines().collect();
    assert_eq!(over_lines.len(), OUTLINE_MAX_LINES + 1, "{over_outline}");
    assert_eq!(
        over_lines[OUTLINE_MAX_LINES],
        "… 1 more line: `codeglance file src/one_over.ts` prints all of it"
    );
}

#[cfg(unix)]
#[test]
fn a_file_whose_outline_cannot_be_built_keeps_the_refusal_without_an_outline() {
    let repo = TempRepo::new();
    repo.write("src/plain.txt", &"a line\n".repeat(LONG_FILE_LINES + 1));
    std::os::unix::fs::symlink(
        repo.root().join("src/plain.txt"),
        repo.root().join("src/alias.ts"),
    )
    .unwrap();
    let reason = refused(&read(&repo.root().join("src/alias.ts"), json!({}))).unwrap();
    assert_eq!(
        reason,
        format!(
            "src/plain.txt is {} lines. Outline it first: `map_file path=\"src/plain.txt\"` from the \
             codeglance MCP server, or `codeglance file src/plain.txt` in Bash. Then read only \
             the lines you need, from the outline's ranges: Read with offset and limit, or \
             `sed -n <first>,<last>p src/plain.txt`; or definitions by name, several at once: \
             `read_symbol names=[\"<name>\"]`, or `codeglance read <name> <name>` in Bash.",
            LONG_FILE_LINES + 1
        )
    );
}

fn compacted_session(home: &Path, summary: Option<&str>) -> std::path::PathBuf {
    let slug = home.join(".claude/projects/-repo");
    std::fs::create_dir_all(&slug).unwrap();
    let mut lines = vec![
        json!({"type": "user", "timestamp": "2026-12-03T09:00:00Z", "message": {"content": "set up the review clone"}}),
        json!({"type": "assistant", "timestamp": "2026-12-03T09:01:00Z", "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "git clone --no-hardlinks ~/src/backend /tmp/review-clone"}}
        ]}}),
        json!({"type": "user", "timestamp": "2026-12-03T09:01:00Z", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "Cloning into '/tmp/review-clone'"}
        ]}}),
        json!({"type": "assistant", "timestamp": "2026-12-03T09:02:00Z", "message": {"content": [
            {"type": "text", "text": "Unrelated: the weather"}
        ]}}),
    ];
    if let Some(summary) = summary {
        lines.push(
            json!({"type": "user", "isCompactSummary": true, "message": {"content": summary}}),
        );
    }
    let file = slug.join("5e551on.jsonl");
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    std::fs::write(&file, text.join("\n")).unwrap();
    file
}

fn compact_event(transcript: &Path, source: &str) -> Value {
    json!({"hook_event_name": "SessionStart", "source": source, "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

fn prompt(transcript: &Path) -> Value {
    json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on", "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

fn tool_done(transcript: &Path) -> Value {
    json!({"hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_response": {}, "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

/// The context `out` adds, answering the event named `event`.
fn added_context(out: &str, event: &str) -> String {
    let answer: Value = serde_json::from_str(out).unwrap();
    assert_eq!(answer["hookSpecificOutput"]["hookEventName"], event);
    answer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The summary of the compaction before, still the transcript's last when
/// the hooks of the next one run.
const BEFORE: &str = "1. Earlier:\n x\n2. Current Work:\n the weather\n3. Next Step:\n the weather";

/// The fewest short files whose lines pass `TOGETHER_LINES`, of `SHARE`
/// lines each, and `src/d.ts` of `D_LINES`, whose `D_MOST` lines are most
/// of it.
const FILES: usize = TOGETHER_LINES / LONG_FILE_LINES + 1;
const SHARE: usize = TOGETHER_LINES / FILES + 1;
const D_LINES: usize = LONG_FILE_LINES;
const D_MOST: usize = D_LINES * MOST_OF_A_FILE_PERCENT / 100;

/// `src/f1.ts` to `src/f<FILES>.ts`, from the `first`.
fn shares(first: usize) -> String {
    (first..=FILES)
        .map(|at| format!("src/f{at}.ts"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn several_files() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(".gitignore", "vendor/\n")
        .write("src/d.ts", &source(D_LINES))
        .write("vendor/v.ts", &source(SHARE))
        .write("notes.md", &"a line\n".repeat(SHARE));
    for at in 1..=FILES {
        repo.write(&format!("src/f{at}.ts"), &source(SHARE));
    }
    repo.commit();
    repo
}

#[test]
fn files_read_whole_in_one_call_are_refused_past_their_lines_together() {
    let repo = several_files();
    const { assert!(SHARE <= LONG_FILE_LINES, "none of them is long alone") };
    let reason = refused(&bash(
        repo.root(),
        &format!("cat {}; cat notes.md", shares(1)),
    ))
    .expect("the files over the lines together");
    let named: Vec<String> = (1..=FILES)
        .map(|at| format!("src/f{at}.ts ({SHARE} lines)"))
        .collect();
    assert_eq!(
        reason,
        format!(
            "{} are {} lines together, read whole. Outline them first: `map_file path=\"src/f1.ts\"` and the same for each from the \
             codeglance MCP server, or `codeglance file src/f1.ts` in Bash. Then read only \
             the lines you need, from the outline's ranges: Read with offset and limit, or \
             `sed -n <first>,<last>p src/f1.ts`; or definitions by name, several at once: \
             `read_symbol names=[\"<name>\"]`, or `codeglance read <name> <name>` in Bash, and read \
             the other files on their own.",
            named.join(", "),
            FILES * SHARE
        )
    );
    let reason = refused(&bash(repo.root(), "cat src/*.ts")).expect("a glob reads them too");
    assert!(
        reason.contains(&format!("are {} lines together", FILES * SHARE + D_LINES)),
        "{reason}"
    );
    const {
        assert!(
            (FILES - 1) * SHARE + D_MOST > TOGETHER_LINES,
            "the case below is over"
        )
    };
    let reason = refused(&bash(
        repo.root(),
        &format!("sed -n 1,{D_MOST}p src/d.ts; cat {}", shares(2)),
    ))
    .expect("a range over most of a file is a whole read");
    assert!(
        reason.contains(&format!("src/d.ts ({D_MOST} lines)")),
        "{reason}"
    );
}

#[test]
fn files_read_whole_together_up_to_the_limit_run() {
    let repo = several_files();
    let part = D_MOST - 1;
    let rest = shares(2);
    for (command, why) in [
        (
            format!("cat {}", shares(1).rsplit_once(' ').unwrap().0),
            "one file fewer stays under the lines together",
        ),
        (
            format!("sed -n 1,{part}p src/d.ts; cat {rest}"),
            "a range over a part of a file is not a whole read",
        ),
        (
            format!("cat vendor/v.ts {rest}"),
            "a file git ignores is not counted",
        ),
        (
            format!("cat notes.md {rest}"),
            "nor is a file with no outline",
        ),
        (
            format!("cat {} | head -50", shares(1)),
            "nor a read cut short by a pipe",
        ),
    ] {
        assert_eq!(
            refused(&bash(repo.root(), &command)),
            None,
            "{why}: {command}"
        );
    }
    let exact = TempRepo::new();
    // Four short files, the most a call reads together and is never refused.
    let full = 4;
    assert_eq!(full * LONG_FILE_LINES, TOGETHER_LINES);
    let names: Vec<String> = (1..=full).map(|at| format!("f{at}.ts")).collect();
    for name in &names {
        exact.write(name, &source(LONG_FILE_LINES));
    }
    exact.write("one.ts", &source(1)).commit();
    assert_eq!(
        refused(&bash(exact.root(), &format!("cat {}", names.join(" ")))),
        None,
        "exactly the lines together"
    );
    assert!(
        refused(&bash(
            exact.root(),
            &format!("cat {} one.ts", names.join(" "))
        ))
        .is_some(),
        "one line past them"
    );
    let one = TempRepo::new();
    one.write("a.ts", &source(LONG_FILE_LINES)).commit();
    let printed = vec!["a.ts"; full + 1].join(" ");
    assert!(
        refused(&bash(one.root(), &format!("cat {printed}"))).is_some(),
        "the same file read again is printed again"
    );
    assert_eq!(
        refused(&bash(one.root(), "cat a.ts")),
        None,
        "one file is judged alone"
    );
}

/// A repository with a class in a library and an ignored copy of it.
fn shop() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(".gitignore", "vendor/\n")
        .write(
            "libs/cart/src/cart.ts",
            "export class Cart {\n  total() {\n    return 1;\n  }\n}\n",
        )
        .write("vendor/cart.ts", "export class Cart {}\n")
        .write("src/lib.rs", "pub fn total() -> u32 {\n    1\n}\n")
        .commit();
    repo
}

/// A grep for where a name is defined runs, however it is written: agents
/// refused one grepped the same name again at once as often as they took
/// the answer, so a refusal saved no tokens.
#[test]
fn a_grep_for_where_a_name_is_defined_runs() {
    let repo = shop();
    for command in [
        r#"grep -rn "export class Cart" libs"#,
        "grep -rn 'class Cart' .",
        "rg 'fn total' src",
        "grep -n 'class Cart' libs/cart/src/cart.ts",
        r"grep -rnE 'class Cart|fn total' .",
        "cd libs && grep -rn 'class Cart' cart | head -3",
    ] {
        assert_eq!(bash(repo.root(), command), "", "{command}");
    }
}

/// In a folder of repositories the tools name a file from the folder, so
/// the refusal does too, and the command it gives finds the file.
#[test]
fn a_long_file_in_a_folder_of_repositories_is_named_from_the_folder() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let _gone = support::CacheGone::of(&root);
    let dir = root.join("api");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/long.ts"), source(LONG_FILE_LINES + 50)).unwrap();
    support::git_in(&dir, &["init", "-q", "-b", "main"]);
    let event = |cwd: &Path| {
        json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": cwd,
            "tool_input": {"file_path": dir.join("src/long.ts")}})
        .to_string()
    };
    let reason = refused(&hook(&event(&root))).expect("refused");
    assert!(
        reason.contains("`codeglance file api/src/long.ts`"),
        "{reason}"
    );
    let file = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["file", "api/src/long.ts"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        file.status.success(),
        "{}",
        String::from_utf8_lossy(&file.stderr)
    );
    let reason = refused(&hook(&event(&dir))).expect("refused");
    assert!(
        reason.contains("`codeglance file src/long.ts`"),
        "inside the repository: {reason}"
    );
}

#[test]
fn a_read_after_a_cd_home_is_judged_from_there() {
    let repo = shop();
    let home = repo.root().parent().unwrap();
    let name = repo.root().file_name().unwrap().to_str().unwrap();
    repo.write("libs/long.ts", &source(LONG_FILE_LINES + 1));
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": repo.root(),
        "tool_input": {"command": format!("cd ~/{name} && cat libs/long.ts")}});
    let reason = refused(&hook_at_home(&event, home)).expect("the read guard follows the cd");
    assert!(
        reason.starts_with(&format!("libs/long.ts is {} lines.", LONG_FILE_LINES + 1)),
        "{reason}"
    );
}

/// The UTC time now, as transcripts write it.
fn utc_now() -> String {
    let out = Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Another session beside `own`, writing now, that edited `files` just now.
fn neighbour_beside(own: &Path, files: &[&str]) {
    let now = utc_now();
    let mut events = vec![json!({"type": "custom-title", "customTitle": "Paint tool"})];
    for file in files {
        events.push(json!({"type": "assistant", "gitBranch": "feat/7", "timestamp": now,
            "message": {"content": [{"type": "tool_use", "name": "Edit", "input": {"file_path": file}}]}}));
    }
    events.push(json!({"type": "assistant", "gitBranch": "feat/7", "message": {"content": [{"type": "text", "text": "Brush added."}]}}));
    let text: Vec<String> = events.iter().map(Value::to_string).collect();
    std::fs::write(own.with_file_name("ne1ghbour.jsonl"), text.join("\n")).unwrap();
}

fn edit_done(transcript: &Path, file: &str) -> Value {
    json!({"hook_event_name": "PostToolUse", "tool_name": "Edit", "tool_input": {"file_path": file}, "tool_response": {}, "session_id": "5e551on", "cwd": "/", "transcript_path": transcript})
}

#[test]
fn a_new_session_hears_of_the_others_and_a_compacted_one_does_not() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    neighbour_beside(&transcript, &[]);
    for source in ["startup", "resume", "clear"] {
        let context = added_context(
            &hook_at_home(&compact_event(&transcript, source), home.path()),
            "SessionStart",
        );
        assert!(
            context.starts_with("Other sessions of this project"),
            "{context}"
        );
        assert!(
            context.contains(
                "- working now · ne1ghbou · \"Paint tool\" · feat/7 · said: \"Brush added.\""
            ),
            "{context}"
        );
    }
    assert_eq!(
        hook_at_home(&compact_event(&transcript, "compact"), home.path()),
        "",
        "a compacted start adds nothing"
    );
}

#[test]
fn an_edit_of_a_file_a_neighbour_just_edited_is_told_once_per_file() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    neighbour_beside(&transcript, &["/r/a.ts", "/r/b.ts"]);
    assert_eq!(
        hook_at_home(&tool_done(&transcript), home.path()),
        "",
        "not an edit"
    );
    assert_eq!(
        hook_at_home(&edit_done(&transcript, "/r/c.ts"), home.path()),
        "",
        "another file"
    );
    let context = added_context(
        &hook_at_home(&edit_done(&transcript, "/r/a.ts"), home.path()),
        "PostToolUse",
    );
    assert!(
        context.starts_with(
            "Session ne1ghbou edited /r/a.ts 0 min ago: \"Paint tool\" · feat/7 · said: \"Brush added.\"."
        ),
        "{context}"
    );
    assert_eq!(
        hook_at_home(&edit_done(&transcript, "/r/a.ts"), home.path()),
        "",
        "told once"
    );
    let context = added_context(
        &hook_at_home(&edit_done(&transcript, "/r/b.ts"), home.path()),
        "PostToolUse",
    );
    assert!(
        context.starts_with("Session ne1ghbou edited /r/b.ts"),
        "{context}"
    );
}

#[test]
fn a_long_context_nudges_on_prompt_submit_once_and_never_on_tool_use() {
    let home = tempfile::tempdir().unwrap();
    let transcript = compacted_session(home.path(), Some(BEFORE));
    let mut text = std::fs::read_to_string(&transcript).unwrap();
    text.push('\n');
    text.push_str(
        &json!({
            "type": "assistant",
            "message": {
                "content": [{"type": "text", "text": "done"}],
                "usage": {
                    "input_tokens": 2_000,
                    "cache_creation_input_tokens": 5_000,
                    "cache_read_input_tokens": 260_000
                }
            }
        })
        .to_string(),
    );
    std::fs::write(&transcript, text).unwrap();

    assert_eq!(
        hook_at_home(&tool_done(&transcript), home.path()),
        "",
        "PostToolUse never nudges"
    );
    let context = added_context(
        &hook_at_home(&prompt(&transcript), home.path()),
        "UserPromptSubmit",
    );
    assert!(
        context.contains("This conversation now holds about 267k tokens of context"),
        "{context}"
    );
    assert_eq!(
        hook_at_home(&prompt(&transcript), home.path()),
        "",
        "noted once per threshold"
    );
}

#[test]
fn claude_event_keeps_claude_answer_even_with_hook_event_name_field() {
    let repo = TempRepo::new();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let file = repo.root().join("src/long.ts");

    let expected = refused(&read(&file, json!({}))).unwrap();
    let both = hook(
        &json!({
            "hook_event_name": "PreToolUse",
            "hookEventName": "PreToolUse",
            "tool_name": "Read",
            "cwd": repo.root(),
            "tool_input": { "file_path": file },
        })
        .to_string(),
    );
    assert_eq!(refused(&both), Some(expected));
}

/// Reading a file again is not refused: most refused rereads were made
/// again at once, each one more response that reads the whole context.
#[test]
fn a_file_read_again_unchanged_runs() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir(repo.path().join(".git")).unwrap();
    std::fs::write(repo.path().join("a.rs"), "fn a() {}\n".repeat(40)).unwrap();
    let transcript = home.path().join(".claude/projects/-repo/5e551on.jsonl");
    let event = |name: &str, command: &str| {
        json!({"hook_event_name": name, "tool_name": "Bash", "cwd": repo.path(),
               "tool_input": {"command": command}, "transcript_path": transcript,
               "tool_response": {"stdout": "fn a() {}\n".repeat(40), "stderr": "", "interrupted": false}})
    };
    for command in ["cat a.rs", "cat -n a.rs", "sed -n 1,30p a.rs", "cat a.rs"] {
        assert_eq!(hook_at_home(&event("PreToolUse", command), home.path()), "");
        hook_at_home(&event("PostToolUse", command), home.path());
    }
}

#[test]
fn a_commit_into_a_symbol_another_agent_claimed_is_refused_once_and_another_runs() {
    let repo = TempRepo::new();
    let cart = "export class Cart {\n  add(x: number) {\n    return x;\n  }\n\n  total() {\n    return 1;\n  }\n}\n";
    repo.write("a.ts", cart).commit();
    let home = tempfile::tempdir().unwrap();
    let claimed = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args([
            "claim",
            "a.ts#Cart.total",
            "--why",
            "totals",
            "--as",
            "codex",
        ])
        .env("HOME", home.path())
        // Run by Codex, the claim would carry its session.
        .env_remove("CODEX_THREAD_ID")
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(claimed.status.success());
    let commit = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": "git commit -m x"},
        "cwd": repo.root(),
        "transcript_path": "/p/session-1.jsonl",
    });
    repo.write("a.ts", &cart.replace("return 1;", "return 2;"));
    repo.git(&["add", "a.ts"]);
    let refused = refused(&hook_at_home(&commit, home.path())).unwrap();
    assert!(
        refused.contains("codex claimed a.ts#Cart.total: \"totals\""),
        "{refused}"
    );
    assert_eq!(
        hook_at_home(&commit, home.path()),
        "",
        "made again, it runs"
    );
    repo.git(&["reset", "-q", "--hard"]);
    repo.write("a.ts", &cart.replace("return x;", "return x + 1;"));
    repo.git(&["add", "a.ts"]);
    assert_eq!(hook_at_home(&commit, home.path()), "", "another function");
}

#[test]
fn an_outline_shown_by_map_file_after_the_call_lets_the_whole_read_run() {
    let repo = TempRepo::new();
    let home = tempfile::tempdir().unwrap();
    repo.write("src/long.ts", &source(LONG_FILE_LINES + 1));
    let file = repo.root().join("src/long.ts");
    let at = |name: &str, tool: &str, input: Value| {
        json!({"hook_event_name": name, "tool_name": tool, "tool_input": input,
               "cwd": repo.root(), "transcript_path": "/t/abc.jsonl",
               "tool_response": {"content": [{"type": "text", "text": "outline"}]}})
    };
    let whole = at("PreToolUse", "Read", json!({"file_path": file}));
    let elsewhere = tempfile::tempdir().unwrap();
    assert!(refused(&hook_at_home(&whole, elsewhere.path())).is_some());
    let shown = at(
        "PostToolUse",
        "mcp__codeglance__map_file",
        json!({"path": "src/long.ts"}),
    );
    hook_at_home(&shown, home.path());
    assert_eq!(refused(&hook_at_home(&whole, home.path())), None);
}
