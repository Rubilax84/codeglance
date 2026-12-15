//! What a refusal of the read guard says: which reads it refused, and the
//! way to what they were after.

use super::OUTLINE_MAX_LINES;
use super::source::{SourceRead, repository_of};
use crate::repo::Root;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The refusal of `refused`, named `names`, the first of them `command` in
/// a command run from the event's cwd; `together` when they are refused
/// for their lines together, `rest` when the call reads other files too,
/// which the agent has to read again.
pub fn refusal(
    refused: &[&SourceRead],
    names: &[String],
    command: &str,
    together: bool,
    rest: bool,
) -> String {
    let what = match together {
        false => refused
            .iter()
            .zip(names)
            .map(|(read, name)| describe_long(read, name))
            .collect::<Vec<_>>()
            .join(", "),
        true => format!(
            "{} are {} lines together, read whole",
            refused
                .iter()
                .zip(names)
                .map(|(read, name)| format!("{name} ({} lines)", read.taken))
                .collect::<Vec<_>>()
                .join(", "),
            refused.iter().map(|read| read.taken).sum::<usize>()
        ),
    };
    let first = names.first().map_or("", String::as_str);
    format!(
        "{what}. Outline {} first: `map_file path=\"{first}\"`{} from the codeglance MCP server, \
         or `codeglance file {command}` in Bash. Then read only the lines you need, from the \
         outline's ranges: Read with offset and limit, or `sed -n <first>,<last>p {command}`; or \
         definitions by name, several at once: `read_symbol names=[\"<name>\"]`, or \
         `codeglance read <name> <name>` in Bash{}.",
        match together {
            false => "it",
            true => "them",
        },
        match together {
            false => "",
            true => " and the same for each",
        },
        match rest {
            true => ", and read the other files on their own",
            false => "",
        }
    )
}

/// Keeps at most `OUTLINE_MAX_LINES` lines of `text`, naming how many were
/// left out when it was longer and the command, for the file `command`,
/// that prints them.
pub fn cap_outline(text: &str, command: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= OUTLINE_MAX_LINES {
        return text.to_owned();
    }
    let left = lines.len() - OUTLINE_MAX_LINES;
    let word = if left == 1 { "line" } else { "lines" };
    let mut kept = lines[..OUTLINE_MAX_LINES].join("\n");
    kept.push_str(&format!(
        "\n… {left} more {word}: `codeglance file {command}` prints all of it"
    ));
    kept
}

fn describe_long(read: &SourceRead, name: &str) -> String {
    match read.range {
        Some((first, last)) => format!(
            "lines {first}-{last} of {name} are most of its {} lines",
            read.lines
        ),
        None => format!("{name} is {} lines", read.lines),
    }
}

/// The file as the agent should name it: from its repository's top level,
/// or from the folder of repositories the session works in, where the
/// tools started there name it so.
pub fn name_of(read: &SourceRead, folder: Option<&Path>) -> String {
    base_of(read, folder)
        .and_then(|base| read.file.strip_prefix(base).ok())
        .and_then(Path::to_str)
        .map_or_else(|| read.relative.clone(), str::to_owned)
}

/// What `name_of` names the file from: the folder of repositories when it
/// holds the file, otherwise its repository's top level.
pub fn base_of<'a>(read: &'a SourceRead, folder: Option<&'a Path>) -> Option<&'a Path> {
    folder
        .filter(|folder| read.file.starts_with(folder))
        .or_else(|| repository_of(&read.file))
}

/// The folder of repositories the session works in, whose tools name a
/// file from there and not from its own repository's top level.
pub fn folder_of(event: &Value) -> Option<PathBuf> {
    let root = Root::find(Path::new(event["cwd"].as_str()?)).ok()?;
    root.repository()
        .is_none()
        .then(|| std::fs::canonicalize(root.dir()).ok())?
}
