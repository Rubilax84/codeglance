//! The calls whose answer comes from codeglance's board.

use serde_json::Value;

const BASH_TOOL: &str = "Bash";
const SERVER_NAME: &str = "codeglance";
/// The tool that looks at the board, after the server's part of its name.
pub(super) const LOOK_TOOL_SUFFIX: &str = "__board";

/// The codeglance server's board tools. The server's name in the client
/// has to hold `codeglance`, as the README sets it up: a tool named only
/// `board` or `note` may be anyone's.
pub(super) fn is_board_tool(tool: &str) -> bool {
    tool.starts_with("mcp__")
        && tool.contains(SERVER_NAME)
        && ["__board", "__note", "__claim", "__release"]
            .iter()
            .any(|suffix| tool.ends_with(suffix))
}

/// A board command on the command line, whose answer names the seat.
pub(super) fn is_board_command(tool: &str, input: &Value) -> bool {
    tool == BASH_TOOL
        && input["command"].as_str().is_some_and(|command| {
            ["board", "note", "claim", "release"]
                .iter()
                .any(|name| command.contains(&format!("{SERVER_NAME} {name}")))
        })
}
