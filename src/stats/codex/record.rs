//! What one line of a Codex rollout is, as far as `stats` counts it: a
//! call in the words Claude Code's transcripts use (a shell command is
//! `Bash` with its `command`, an MCP tool `mcp__<server>__<tool>`), so the
//! one classification judges both; an answer to a call; one response's
//! tokens; or nothing to count. A record this reader does not know, as a
//! newer Codex may write, is nothing.
//!
//! Codex writes a call two ways. As a response item, `function_call` (or
//! `local_shell_call`, `custom_tool_call`) answered by a later
//! `*_output` of the same `call_id`. Or, when the model writes a script
//! (`custom_tool_call` named `exec`, "code mode") that calls the tools
//! itself, as an `item_completed` event per call the script made, the call
//! and its answer in one; the script's own call and output are left out,
//! as its answer repeats theirs. Only items made inside a script (an
//! `exec-` id) are read, so a call is never counted from both.

use super::super::ledger::text_bytes;
use serde_json::{Value, json};

const RESPONSE_ITEM: &str = "response_item";
const EVENT: &str = "event_msg";
/// A code-mode script: the calls it makes come as items of their own.
const SCRIPT: &str = "exec";
/// An item made by a call inside a script.
const SCRIPT_ITEM_PREFIX: &str = "exec-";
/// The tools that run a shell command.
const SHELLS: &[&str] = &[
    "shell",
    "container.exec",
    "local_shell",
    "exec_command",
    "shell_command",
];
/// The shell options after which the next word is the command line.
const SHELL_SCRIPT_FLAGS: &[&str] = &["-c", "-lc"];
/// Claude Code's name of the shell tool, which `classify` reads.
const BASH: &str = "Bash";
const MCP_PREFIX: &str = "mcp__";
const MCP_SEPARATOR: &str = "__";
/// Codex's patch tool; a patch made inside a script comes as a file change.
const APPLY_PATCH: &str = "apply_patch";
/// The longest tool name kept; a longer one, or one with a character
/// beyond these, is counted as `other`, so no rollout text is printed.
const NAME_MAX: usize = 64;
const NAME_PUNCTUATION: &[char] = &['_', '-', '.'];
const OTHER: &str = "other";

#[derive(Debug, PartialEq)]
pub(super) enum Record {
    /// A call, answered by an `Answer` of the same id.
    Call {
        id: String,
        name: String,
        input: Value,
    },
    Answer {
        id: String,
        bytes: u64,
    },
    /// A call made inside a script, with the bytes of its answer.
    Done {
        id: String,
        name: String,
        input: Value,
        bytes: u64,
    },
    /// The token counts Codex wrote after a response.
    Usage(Value),
    Nothing,
}

/// What the rollout line `event` is.
pub(super) fn of(event: &Value) -> Record {
    let payload = &event["payload"];
    let kind = payload["type"].as_str().unwrap_or_default();
    match event["type"].as_str().unwrap_or_default() {
        RESPONSE_ITEM => response_item(kind, payload),
        EVENT => match kind {
            "item_completed" => done(&payload["item"]),
            "token_count" => Record::Usage(payload["info"].clone()),
            _ => Record::Nothing,
        },
        _ => Record::Nothing,
    }
}

fn response_item(kind: &str, payload: &Value) -> Record {
    let id = payload["call_id"].as_str().unwrap_or_default().to_owned();
    let name = payload["name"].as_str().unwrap_or_default();
    let (name, input) = match kind {
        "function_call" => {
            let arguments = payload["arguments"].as_str().unwrap_or_default();
            let arguments = serde_json::from_str(arguments).unwrap_or(Value::Null);
            in_claude_words(name, &arguments)
        }
        "local_shell_call" => shell(&payload["action"]["command"]),
        "custom_tool_call" if name != SCRIPT => in_claude_words(name, &Value::Null),
        "function_call_output" | "custom_tool_call_output" => {
            let bytes = text_bytes(&payload["output"]);
            return Record::Answer { id, bytes };
        }
        _ => return Record::Nothing,
    };
    Record::Call { id, name, input }
}

/// A call made inside a script: a shell command, an MCP tool, a patch or
/// another kind of item Codex names (`web.search`).
fn done(item: &Value) -> Record {
    let id = item["id"].as_str().unwrap_or_default();
    if !id.starts_with(SCRIPT_ITEM_PREFIX) {
        return Record::Nothing;
    }
    let text = |field: &str| item[field].as_str().map_or(0, str::len) as u64;
    let ((name, input), bytes) = match item["type"].as_str().unwrap_or_default() {
        "CommandExecution" => (shell(&item["command"]), text("aggregated_output")),
        "McpToolCall" => {
            let name = mcp_name(item["server"].as_str(), item["tool"].as_str());
            let bytes = text_bytes(&item["result"]["content"]) + text("error");
            ((name, item["arguments"].clone()), bytes)
        }
        "FileChange" => (
            (APPLY_PATCH.to_owned(), json!({})),
            text("stdout") + text("stderr"),
        ),
        "Extension" => {
            let name = item["kind"].as_str().map_or(OTHER, safe_name).to_owned();
            let bytes = item["results"].to_string().len() as u64;
            ((name, json!({})), bytes)
        }
        _ => return Record::Nothing,
    };
    Record::Done {
        id: id.to_owned(),
        name,
        input,
        bytes,
    }
}

/// The tool `name` with `arguments`, as Claude Code would name the call:
/// a shell is `Bash`, an MCP tool keeps its server and tool, anything
/// else its name, with no input to read.
fn in_claude_words(name: &str, arguments: &Value) -> (String, Value) {
    if SHELLS.contains(&name) {
        let command = match &arguments["command"] {
            Value::Null => &arguments["cmd"],
            command => command,
        };
        return shell(command);
    }
    if let Some((server, tool)) = name
        .strip_prefix(MCP_PREFIX)
        .unwrap_or(name)
        .split_once(MCP_SEPARATOR)
    {
        return (mcp_name(Some(server), Some(tool)), arguments.clone());
    }
    (safe_name(name).to_owned(), json!({}))
}

/// A shell call of `command`: a command line, or its words; `sh -lc LINE`
/// is the line.
fn shell(command: &Value) -> (String, Value) {
    let line = match command {
        Value::String(line) => line.clone(),
        Value::Array(words) => {
            let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
            match words.as_slice() {
                [.., flag, line] if SHELL_SCRIPT_FLAGS.contains(flag) => (*line).to_owned(),
                words => words.join(" "),
            }
        }
        _ => String::new(),
    };
    (BASH.to_owned(), json!({ "command": line }))
}

/// `mcp__<server>__<tool>`, or `other` when either is missing or no name.
fn mcp_name(server: Option<&str>, tool: Option<&str>) -> String {
    match (server.map(safe_name), tool.map(safe_name)) {
        (Some(server), Some(tool)) if server != OTHER && tool != OTHER => {
            format!("{MCP_PREFIX}{server}{MCP_SEPARATOR}{tool}")
        }
        _ => OTHER.to_owned(),
    }
}

/// `name` when it is a name (letters, digits, `_-.`, at most 64), else
/// `other`.
fn safe_name(name: &str) -> &str {
    let is_name = !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || NAME_PUNCTUATION.contains(&c));
    match is_name {
        true => name,
        false => OTHER,
    }
}

/// Whether `id` names a session: a name as tool names are, so a session's
/// name prints no rollout text either.
pub(super) fn is_session_id(id: &str) -> bool {
    safe_name(id) != OTHER
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(payload: Value) -> Value {
        json!({"type": RESPONSE_ITEM, "payload": payload})
    }

    fn completed(item: Value) -> Value {
        json!({"type": EVENT, "payload": {"type": "item_completed", "item": item}})
    }

    fn call(name: &str, input: Value) -> Record {
        Record::Call {
            id: "c".into(),
            name: name.into(),
            input,
        }
    }

    #[test]
    fn a_shell_function_call_is_bash_with_its_command_line() {
        let shell = |name: &str, arguments: Value| {
            of(&item(json!({
                "type": "function_call", "call_id": "c", "name": name,
                "arguments": arguments.to_string()
            })))
        };
        let bash = |line: &str| call(BASH, json!({ "command": line }));
        assert_eq!(
            shell("shell", json!({"command": ["bash", "-lc", "rg -n x src"]})),
            bash("rg -n x src")
        );
        assert_eq!(
            shell("shell", json!({"command": ["cat", "a.rs"]})),
            bash("cat a.rs")
        );
        assert_eq!(
            shell("exec_command", json!({"cmd": "sed -n 1,5p a.rs"})),
            bash("sed -n 1,5p a.rs")
        );
        assert_eq!(shell("shell_command", json!({"command": "ls"})), bash("ls"));
        assert_eq!(
            of(&item(
                json!({"type": "function_call", "call_id": "c", "name": "shell", "arguments": "{"})
            )),
            bash(""),
            "arguments that are no JSON: a command with no line"
        );
        assert_eq!(
            of(&item(json!({
                "type": "local_shell_call", "call_id": "c",
                "action": {"type": "exec", "command": ["zsh", "-c", "grep -rn y ."]}
            }))),
            bash("grep -rn y .")
        );
    }

    #[test]
    fn an_mcp_tool_keeps_its_server_and_tool_and_another_tool_its_name() {
        let function = |name: &str| {
            of(&item(json!({
                "type": "function_call", "call_id": "c", "name": name, "arguments": "{\"name\":\"Cart\"}"
            })))
        };
        let args = json!({"name": "Cart"});
        assert_eq!(
            function("mcp__codeglance__find_symbol"),
            call("mcp__codeglance__find_symbol", args.clone())
        );
        assert_eq!(
            function("codeglance__read_symbol"),
            call("mcp__codeglance__read_symbol", args)
        );
        assert_eq!(function("update_plan"), call("update_plan", json!({})));
        assert_eq!(
            function("a b\u{1b}[31m"),
            call(OTHER, json!({})),
            "no text but a name"
        );
        assert_eq!(
            of(&item(
                json!({"type": "custom_tool_call", "call_id": "c", "name": "apply_patch", "input": "*** x"})
            )),
            call(APPLY_PATCH, json!({}))
        );
    }

    #[test]
    fn a_script_s_own_call_is_nothing_and_its_output_an_answer_to_no_call() {
        assert_eq!(
            of(&item(
                json!({"type": "custom_tool_call", "call_id": "s", "name": SCRIPT, "input": "text(1)"})
            )),
            Record::Nothing
        );
        assert_eq!(
            of(&item(json!({
                "type": "custom_tool_call_output", "call_id": "s",
                "output": [{"type": "input_text", "text": "abc"}, {"type": "input_text", "text": "de"}]
            }))),
            Record::Answer {
                id: "s".into(),
                bytes: 5
            }
        );
        assert_eq!(
            of(&item(
                json!({"type": "function_call_output", "call_id": "c", "output": "four"})
            )),
            Record::Answer {
                id: "c".into(),
                bytes: 4
            }
        );
    }

    #[test]
    fn each_kind_of_item_a_script_made_is_its_call_and_its_answer() {
        let done = |name: &str, input: Value, bytes: u64| Record::Done {
            id: "exec-1".into(),
            name: name.into(),
            input,
            bytes,
        };
        assert_eq!(
            of(&completed(json!({
                "type": "CommandExecution", "id": "exec-1",
                "command": ["/bin/zsh", "-lc", "cat src/lib.rs"], "aggregated_output": "12345"
            }))),
            done(BASH, json!({"command": "cat src/lib.rs"}), 5)
        );
        assert_eq!(
            of(&completed(json!({
                "type": "McpToolCall", "id": "exec-1", "server": "codeglance", "tool": "map_file",
                "arguments": {"path": "a.rs"}, "result": {"content": [{"type": "text", "text": "abc"}]}
            }))),
            done("mcp__codeglance__map_file", json!({"path": "a.rs"}), 3)
        );
        assert_eq!(
            of(&completed(json!({
                "type": "McpToolCall", "id": "exec-1", "server": "codeglance", "tool": "claim",
                "arguments": {}, "error": "refused"
            }))),
            done("mcp__codeglance__claim", json!({}), 7)
        );
        assert_eq!(
            of(&completed(json!({
                "type": "McpToolCall", "id": "exec-1", "server": "a b", "tool": "map_file",
                "arguments": {}, "result": {"content": []}
            }))),
            done(OTHER, json!({}), 0),
            "a server that is no name prints no text"
        );
        assert_eq!(
            of(&completed(
                json!({"type": "FileChange", "id": "exec-1", "stdout": "ok", "stderr": "!"})
            )),
            done(APPLY_PATCH, json!({}), 3)
        );
        assert_eq!(
            of(&completed(
                json!({"type": "Extension", "id": "exec-1", "kind": "web.search", "results": [1]})
            )),
            done("web.search", json!({}), 3)
        );
    }

    #[test]
    fn an_item_outside_a_script_or_of_an_unknown_kind_is_nothing() {
        assert_eq!(
            of(&completed(
                json!({"type": "CommandExecution", "id": "call_1", "command": "ls"})
            )),
            Record::Nothing,
            "its function call counts it"
        );
        for kind in ["AgentMessage", "Reasoning", "UserMessage", "Hologram"] {
            assert_eq!(
                of(&completed(json!({"type": kind, "id": "exec-1"}))),
                Record::Nothing,
                "{kind}"
            );
        }
        for line in [
            json!({"type": "session_meta", "payload": {"id": "x"}}),
            json!({"type": "turn_context", "payload": {}}),
            json!({"type": "world_state", "payload": {}}),
            json!({"type": "event_msg", "payload": {"type": "task_started"}}),
            item(json!({"type": "message", "role": "assistant"})),
            item(json!({"type": "reasoning"})),
            item(json!({"type": "future_call", "call_id": "c"})),
            json!({"type": "token_usage_record", "payload": "{}"}),
            json!("a string"),
        ] {
            assert_eq!(of(&line), Record::Nothing, "{line}");
        }
    }

    #[test]
    fn a_token_count_is_its_info() {
        let info = json!({"last_token_usage": {"input_tokens": 3}});
        assert_eq!(
            of(&json!({"type": EVENT, "payload": {"type": "token_count", "info": info}})),
            Record::Usage(info)
        );
    }

    #[test]
    fn a_session_id_is_a_name() {
        assert!(is_session_id("01a26f5a-a557-7620-a9ed-470312dff42c"));
        assert!(!is_session_id(""));
        assert!(!is_session_id("../../etc"));
        assert!(!is_session_id(&"a".repeat(NAME_MAX + 1)));
    }
}
