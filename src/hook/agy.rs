//! Antigravity (agy) hook translation: reshapes a camelCase `PreToolUse`
//! event into the Claude Code shape the guards already read, and wraps
//! their refusal in agy's `{"decision":"deny","reason":...}` answer.
//! Anything not refused prints nothing so agy keeps its own permission
//! prompt instead of widening access with `"allow"`.
//!
//! The guards keep what a session saw and refused (the way past a refusal,
//! the files outlined) in a folder named after Claude Code's transcript.
//! Agy's conversation stands for it: its id, hashed, names the folder, so
//! a refused call made again runs once here too. A command runs in its own
//! `Cwd` when it names one, and is judged only when that `Cwd` is within
//! the reach of the conversation's own `cwd`.

use super::{BASH_TOOL, PRE_TOOL_USE, guard_refusal};
use crate::roots::Reach;
use serde_json::{Map, Value, json};
use std::path::Path;

const READ_TOOL: &str = "Read";
const VIEW_FILE: &str = "view_file";
const READ_FILE: &str = "read_file";
const RUN_COMMAND: &str = "run_command";
const PATH_KEYS: &[&str] = &["AbsolutePath", "Path", "TargetFile"];
/// What names the conversation.
const CONVERSATION_ID: &str = "conversationId";
/// Where a command runs, among `run_command`'s arguments.
const COMMAND_CWD: &str = "Cwd";
/// The start of a conversation's folder name, apart from Claude Code's.
const SESSION_PREFIX: &str = "agy-";
/// How much of the hashed id names the folder.
const SESSION_HASH_CHARS: usize = 16;

/// Whether `event` is an Antigravity hook event (camelCase `hookEventName`
/// without Claude Code's snake_case `hook_event_name`).
pub(super) fn is_event(event: &Value) -> bool {
    event.get("hookEventName").is_some() && event.get("hook_event_name").is_none()
}

/// Antigravity's answer to `event`, or `None` to print nothing.
pub(super) fn answer(event: &Value) -> Option<Value> {
    let claude = to_claude(event)?;
    let reason = guard_refusal(&claude)?;
    Some(json!({
        "decision": "deny",
        "reason": reason,
    }))
}

/// Reshapes an agy `PreToolUse` event for `view_file`, `read_file` or
/// `run_command` into the Claude Code event `ReadGuard` and `GrepGuard`
/// expect; any other event or tool yields `None`.
fn to_claude(event: &Value) -> Option<Value> {
    if event.get("hookEventName").and_then(Value::as_str) != Some(PRE_TOOL_USE) {
        return None;
    }
    let tool_call = event.get("toolCall")?;
    let name = tool_call.get("name").and_then(Value::as_str)?;
    let args = tool_call.get("args")?;
    let event_cwd = event.get("cwd").cloned().unwrap_or(Value::Null);
    let (tool_name, tool_input, cwd) = match name {
        VIEW_FILE | READ_FILE => (READ_TOOL, read_input(args)?, event_cwd),
        RUN_COMMAND => {
            let cwd = args.get(COMMAND_CWD).filter(|cwd| cwd.is_string());
            if let Some(cwd) = cwd.and_then(Value::as_str) {
                // The guards judge from where the command runs; the reach
                // is the conversation's, which the model does not choose.
                let reach = Reach::of_cwd(Path::new(event_cwd.as_str()?))?;
                if !reach.holds(Path::new(cwd)) {
                    return None;
                }
            }
            (
                BASH_TOOL,
                bash_input(args)?,
                cwd.cloned().unwrap_or(event_cwd),
            )
        }
        _ => return None,
    };
    let mut claude = json!({
        "hook_event_name": PRE_TOOL_USE,
        "tool_name": tool_name,
        "cwd": cwd,
        "tool_input": tool_input,
    });
    if let Some(session) = session_of(event) {
        claude["transcript_path"] = json!(session);
    }
    Some(claude)
}

/// The name the guards key the conversation's folder by, as the path of a
/// transcript: the conversation's id hashed, so no id names a folder
/// outside theirs.
fn session_of(event: &Value) -> Option<String> {
    let id = event.get(CONVERSATION_ID).and_then(Value::as_str)?;
    let hash = crate::hash::sha256(id.as_bytes());
    Some(format!(
        "{SESSION_PREFIX}{}.jsonl",
        &hash[..SESSION_HASH_CHARS]
    ))
}

fn read_input(args: &Value) -> Option<Value> {
    let path = PATH_KEYS
        .iter()
        .find_map(|key| args.get(*key).and_then(Value::as_str))?;
    let mut input = Map::new();
    input.insert("file_path".into(), json!(path));
    match (
        args.get("StartLine").and_then(Value::as_u64),
        args.get("EndLine").and_then(Value::as_u64),
    ) {
        (Some(start), Some(end)) => {
            let start = start.max(1);
            let limit = end.checked_sub(start).map_or(0, |d| d.saturating_add(1));
            input.insert("offset".into(), json!(start));
            input.insert("limit".into(), json!(limit));
        }
        (Some(start), None) => {
            input.insert("offset".into(), json!(start));
        }
        (None, Some(end)) => {
            input.insert("limit".into(), json!(end));
        }
        (None, None) => {}
    }
    Some(Value::Object(input))
}

fn bash_input(args: &Value) -> Option<Value> {
    let command = args.get("CommandLine").and_then(Value::as_str)?;
    Some(json!({ "command": command }))
}
