use codeglance::transcript::{Entry, EntryKind, allowed, entries};
use serde_json::{Value, json};
use std::path::PathBuf;

fn jsonl(lines: &[Value]) -> String {
    lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

fn user(content: Value) -> Value {
    json!({"type": "user", "timestamp": "2026-12-03T09:17:44.120Z", "message": {"role": "user", "content": content}})
}

fn assistant(content: Value) -> Value {
    json!({"type": "assistant", "timestamp": "2026-12-03T09:18:02.000Z", "message": {"role": "assistant", "content": content}})
}

fn entry(number: usize, time: &str, kind: EntryKind, text: &str) -> Entry {
    Entry {
        number,
        time: time.to_owned(),
        kind,
        text: text.to_owned(),
    }
}

#[test]
fn what_was_said_and_each_tool_call_with_its_result_are_entries_in_order() {
    let lines = jsonl(&[
        user(json!("clone the repo")),
        assistant(json!([
            {"type": "thinking", "thinking": "hmm"},
            {"type": "text", "text": "Cloning it."},
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "git clone a\ncd a", "timeout": 600}}
        ])),
        user(
            json!([{"type": "tool_result", "tool_use_id": "t1", "content": "Cloning into 'a'..."}]),
        ),
        user(json!([{"type": "text", "text": "and then?"}])),
    ]);
    assert_eq!(
        entries(&lines),
        [
            entry(1, "2026-12-03 09:17", EntryKind::User, "clone the repo"),
            entry(2, "2026-12-03 09:18", EntryKind::Assistant, "Cloning it."),
            entry(
                3,
                "2026-12-03 09:18",
                EntryKind::Tool("Bash".into()),
                "command: git clone a\ncd a\ntimeout: 600\n=> Cloning into 'a'..."
            ),
            entry(4, "2026-12-03 09:17", EntryKind::User, "and then?"),
        ]
    );
}

#[test]
fn a_result_of_blocks_is_their_text_and_a_call_without_one_stays_as_asked() {
    let lines = jsonl(&[
        assistant(json!([
            {"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "/a.png"}},
            {"type": "tool_use", "id": "t2", "name": "Bash", "input": {"command": "sleep 99"}}
        ])),
        user(
            json!([{"type": "tool_result", "tool_use_id": "t1", "content": [
                {"type": "text", "text": "one"}, {"type": "image", "source": {}}, {"type": "text", "text": "two"}
            ]}]),
        ),
        user(json!([{"type": "tool_result", "tool_use_id": "unknown", "content": "lost"}])),
    ]);
    let found = entries(&lines);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].text, "file_path: /a.png\n=> one\n[image]\ntwo");
    assert_eq!(found[1].text, "command: sleep 99", "still running");
}

#[test]
fn summaries_subagents_recalls_noise_and_broken_lines_are_left_out() {
    let lines = [
        "not json".to_owned(),
        json!({"type": "system", "subtype": "compact_boundary"}).to_string(),
        json!({"type": "user", "isCompactSummary": true, "message": {"content": "This session is being continued"}}).to_string(),
        json!({"type": "user", "isSidechain": true, "message": {"content": "a subagent's prompt"}}).to_string(),
        user(json!("  ")).to_string(),
        assistant(json!([{"type": "text", "text": "\n"}])).to_string(),
        assistant(json!([{"type": "tool_use", "id": "r", "name": "Bash", "input": {"command": "codeglance recall \"x\" --transcript /t.jsonl"}}])).to_string(),
        user(json!([{"type": "tool_result", "tool_use_id": "r", "content": "#1 ..."}])).to_string(),
        assistant(json!([{"type": "tool_use", "id": "p", "name": "Bash", "input": {"command": "codeglance recall \"x\" --sessions 20"}}])).to_string(),
        assistant(json!([{"type": "tool_use", "id": "d", "name": "Bash", "input": {"command": "cargo run -- recall \"x\" --transcript /t.jsonl"}}])).to_string(),
        assistant(json!([{"type": "tool_use", "id": "k", "name": "Bash", "input": {"command": "grep recall notes.md"}}])).to_string(),
        user(json!("kept")).to_string(),
    ]
    .join("\n");
    let found = entries(&lines);
    let texts: Vec<&str> = found.iter().map(|entry| entry.text.as_str()).collect();
    assert_eq!(texts, ["command: grep recall notes.md", "kept"]);
    assert_eq!(found[1].number, 2, "numbered after what is left out");
}

/// A `<config>/projects/<slug>/` tree with one transcript in it.
fn config_tree(config: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let slug = dir.path().join(config).join("projects").join("-repo");
    std::fs::create_dir_all(&slug).unwrap();
    let file = slug.join("4f03e3c1.jsonl");
    std::fs::write(&file, "{}\n").unwrap();
    (dir, file)
}

#[test]
fn only_a_transcript_under_a_claude_config_may_be_read() {
    for config in [".claude", ".claude-work", ".claude-personal"] {
        let (_dir, file) = config_tree(config);
        assert!(allowed(&file).is_ok(), "{config}");
    }
    let (dir, file) = config_tree(".claude");
    let subagent = file.with_extension("").join("subagents").join("a.jsonl");
    std::fs::create_dir_all(subagent.parent().unwrap()).unwrap();
    std::fs::write(&subagent, "{}\n").unwrap();
    assert!(allowed(&subagent).is_ok(), "a subagent's transcript");
    let notes = file.with_file_name("notes.txt");
    std::fs::write(&notes, "x").unwrap();
    let error = allowed(&notes).unwrap_err().to_string();
    assert!(error.contains("not a Claude Code transcript"), "{error}");
    let (_other, elsewhere) = config_tree("work");
    assert!(allowed(&elsewhere).is_err(), "projects/ outside a config");
    let loose = dir.path().join("a.jsonl");
    std::fs::write(&loose, "{}\n").unwrap();
    assert!(allowed(&loose).is_err(), "no projects/ at all");
    assert!(allowed(&dir.path().join("missing.jsonl")).is_err());
    assert!(allowed(file.parent().unwrap()).is_err(), "a directory");
    let named_like_one = file.with_file_name("folder.jsonl");
    std::fs::create_dir(&named_like_one).unwrap();
    assert!(
        allowed(&named_like_one).is_err(),
        "a directory named .jsonl"
    );
    let history = dir.path().join(".claude/history.jsonl");
    std::fs::write(&history, "{}\n").unwrap();
    assert!(
        allowed(&history).is_err(),
        "a config's own file, not under projects/"
    );
}

#[cfg(unix)]
#[test]
fn a_link_into_a_config_from_outside_is_judged_by_where_it_points() {
    let (dir, file) = config_tree(".claude");
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.jsonl");
    std::fs::write(&secret, "{}\n").unwrap();
    let link = file.with_file_name("link.jsonl");
    std::os::unix::fs::symlink(&secret, &link).unwrap();
    assert!(allowed(&link).is_err());
    let back = outside.path().join("back.jsonl");
    std::os::unix::fs::symlink(&file, &back).unwrap();
    assert!(allowed(&back).is_ok());
    drop(dir);
}

/// A transcript read from disk a line at a time gives what the whole text
/// gives, and a line that is not UTF-8 costs only itself.
#[test]
fn a_transcript_on_disk_is_read_line_by_line_past_a_broken_line() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("session.jsonl");
    let first = user(json!("clone the repo")).to_string();
    let last = assistant(json!([{"type": "text", "text": "Cloned."}])).to_string();
    let mut bytes = format!("{first}\n").into_bytes();
    bytes.extend_from_slice(b"{\"type\": \"user\", \"bad\": \"\xff\xfe\"}\n");
    bytes.extend_from_slice(last.as_bytes());
    std::fs::write(&file, &bytes).unwrap();
    let read = codeglance::transcript::read(&file).unwrap();
    assert_eq!(read, entries(&format!("{first}\n{last}")));
    assert_eq!(read.len(), 2);
    assert!(codeglance::transcript::read(&dir.path().join("none.jsonl")).is_err());
}
