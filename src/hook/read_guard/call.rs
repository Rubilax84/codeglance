//! The files whose outline a `PostToolUse` event showed: a `codeglance file`
//! command of Bash, or the MCP server's `map_file`. A call that failed,
//! came back cut short or was piped into another command shows none.

use crate::hook::{BASH_TOOL, home, read_guard::repository_of};
use crate::shell;
use serde_json::Value;
use std::path::{Path, PathBuf};

const PROGRAM: &str = "codeglance";
const FILE_COMMAND: &str = "file";
const MCP_PREFIX: &str = "mcp__";
const MAP_FILE_SUFFIX: &str = "__map_file";
/// Set on a Bash answer too long to show: the agent saw a part of it.
const PERSISTED: &str = "persistedOutputPath";

/// The files (canonical, in a repository) whose outline `event` showed.
pub fn outlined_files(event: &Value) -> Vec<PathBuf> {
    let cwd = Path::new(event["cwd"].as_str().unwrap_or_default());
    let named = match event["tool_name"].as_str() {
        Some(BASH_TOOL) => in_bash(event, cwd),
        Some(tool) if is_map_file(tool) => in_mcp(event, cwd),
        _ => Vec::new(),
    };
    named
        .into_iter()
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .filter(|path| path.is_file() && repository_of(path).is_some())
        .collect()
}

/// The `map_file` of the codeglance server, however the client names it.
fn is_map_file(tool: &str) -> bool {
    tool.starts_with(MCP_PREFIX) && tool.contains(PROGRAM) && tool.ends_with(MAP_FILE_SUFFIX)
}

/// The path of an MCP `map_file` that did not fail: from the repository's
/// top level, or from the directory the session works in; with `repo`,
/// from that repository instead.
fn in_mcp(event: &Value, cwd: &Path) -> Vec<PathBuf> {
    let response = &event["tool_response"];
    let Some(path) = event["tool_input"]["path"].as_str() else {
        return Vec::new();
    };
    if response.is_null() || response["isError"] == true {
        return Vec::new();
    }
    // With `repo` the path is that repository's, never the session's: a
    // file of the same name here was not outlined.
    let base = match event["tool_input"]["repo"].as_str() {
        Some(repo) if Path::new(repo).is_absolute() => PathBuf::from(repo),
        Some(_) => return Vec::new(),
        None => cwd.to_path_buf(),
    };
    let from_top = repository_of(&base).map(|top| top.join(path));
    from_top
        .into_iter()
        .chain([base.join(path)])
        .filter(|candidate| candidate.is_file())
        .take(1)
        .collect()
}

/// The files of every plain `codeglance file PATH` of a Bash call whose
/// answer came back whole and with something in it, under the `cd`s before
/// it. A pipe after it may cut the outline, so it counts for nothing.
fn in_bash(event: &Value, cwd: &Path) -> Vec<PathBuf> {
    let response = &event["tool_response"];
    let shown = response["stdout"].as_str().unwrap_or_default();
    let Some(command) = event["tool_input"]["command"].as_str() else {
        return Vec::new();
    };
    if shown.trim().is_empty() || !bash_whole(response) {
        return Vec::new();
    }
    let segments = shell::segments(command);
    shell::located(&segments, home().as_deref())
        .into_iter()
        .filter(|(at, _)| !segments.get(at + 1).is_some_and(|next| next.piped))
        .filter(|(at, _)| !segments[*at].piped)
        .filter_map(|(at, dir)| Some(cwd.join(dir).join(file_of(&segments[at].text)?)))
        .collect()
}

/// Whether a Bash answer came back whole: not interrupted, nothing on
/// stderr (a file it could not read), not too long to show.
fn bash_whole(response: &Value) -> bool {
    response["stdout"].is_string()
        && response["interrupted"] != true
        && response["isImage"] != true
        && response[PERSISTED].is_null()
        && response["stderr"].as_str().unwrap_or_default().is_empty()
}

/// `PATH` of `codeglance file PATH`; any other command, none.
fn file_of(text: &str) -> Option<String> {
    let words = shell::words(text);
    match shell::command(&words) {
        [program, command, path]
            if shell::program(program) == PROGRAM
                && command == FILE_COMMAND
                && !path.starts_with('-') =>
        {
            Some(path.clone())
        }
        _ => None,
    }
}
