//! `PostToolUse`: after a grep in Bash that asked where a name is defined
//! has run, one line of context names where, and the tool that prints only
//! that definition. Nothing is refused or run again: the agent learns the
//! tool at the moment it needed it, without a turn of its own. Refusing
//! such greps taught nothing; agents grepped the same name again.
//!
//! The line stays in the context for every later response, so it is given
//! rarely: only for a pattern that plainly asks for a definition
//! (`pattern`), when the grep printed it in at most two files and their
//! outlines hold one or two definitions of exactly that name (`places`),
//! and at most `HINTS_PER_CONTEXT` times in a session, a subagent counting
//! as a session of its own. A grep that printed nothing, a call without a
//! session's folder to count in, any other command: nothing is said. Only
//! the command line is read for those; the files only for a grep that asked.

mod pattern;
mod places;
mod search;

use super::board_memory::Memory;
use super::{BASH_TOOL, home};
use crate::outline::Outliners;
use places::Place;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub use places::{MOST_FILES, MOST_PLACES};

/// How many hints one context is given; then it is taught.
pub const HINTS_PER_CONTEXT: usize = 3;
/// The context's count of hints given, in its folder.
const HINTS_FILE: &str = "grep-hints";

pub struct GrepHint {
    /// The folder sessions keep their own files in; without an absolute
    /// one there is no counting, so no hint.
    sessions: PathBuf,
}

impl GrepHint {
    pub fn new(sessions: PathBuf) -> Self {
        GrepHint { sessions }
    }

    /// The hint for the Bash call `event` reports on, if it earns one.
    pub fn notice(&self, event: &Value) -> Option<String> {
        if event["tool_name"].as_str() != Some(BASH_TOOL) || !self.sessions.is_absolute() {
            return None;
        }
        let search = search::search(event["tool_input"]["command"].as_str()?, home().as_deref())?;
        let printed = printed(&event["tool_response"])?;
        let memory = Memory::of(&self.sessions, event)?;
        let given = hints_given(&memory);
        if given >= HINTS_PER_CONTEXT {
            return None;
        }
        let cwd = Path::new(event["cwd"].as_str()?);
        let places = places::places(&search, printed, cwd, &Outliners::standard())?;
        memory.write(HINTS_FILE, &(given + 1).to_string());
        Some(hint(&search.wanted.name, &places))
    }
}

/// What the grep printed, when it ran to its end and printed something.
fn printed(response: &Value) -> Option<&str> {
    let printed = response["stdout"].as_str().or(response.as_str())?;
    let whole = response["interrupted"] != true;
    (whole && !printed.trim().is_empty()).then_some(printed)
}

fn hints_given(memory: &Memory) -> usize {
    memory
        .read(HINTS_FILE)
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or(0)
}

/// `name` is defined at `places`, and the call that prints only that.
fn hint(name: &str, places: &[Place]) -> String {
    let at: Vec<String> = places
        .iter()
        .map(|place| {
            let definition = &place.definition;
            let line = definition.name_line.unwrap_or(definition.line);
            format!("{}:{line} ({})", place.shown, definition.kind.label())
        })
        .collect();
    format!(
        "`{name}` is defined at {}. Next time, `read_symbol name=\"{name}\"` (codeglance MCP) or \
         `codeglance read {name}` prints just its lines.",
        at.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn without_an_absolute_sessions_folder_nothing_is_counted_so_nothing_is_said() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path().canonicalize().unwrap();
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .output()
            .unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/cart.ts"), "export class Cart {}\n").unwrap();
        let event = json!({"tool_name": BASH_TOOL, "cwd": root,
                           "transcript_path": root.join("t.jsonl"),
                           "tool_input": {"command": "grep -rn 'class Cart' src"},
                           "tool_response": {"stdout": "src/cart.ts:1:export class Cart {}"}});
        let sessions = tempfile::tempdir().unwrap();
        let told = GrepHint::new(sessions.path().to_path_buf()).notice(&event);
        assert!(told.is_some_and(|hint| hint.starts_with("`Cart` is defined at src/cart.ts:1")));
        assert_eq!(GrepHint::new(PathBuf::new()).notice(&event), None);
    }

    #[test]
    fn the_output_counts_when_whole_and_not_blank() {
        assert_eq!(printed(&json!({"stdout": "a:1:x"})), Some("a:1:x"));
        assert_eq!(printed(&json!("a:1:x")), Some("a:1:x"));
        assert_eq!(printed(&json!({"stdout": " \n"})), None);
        assert_eq!(printed(&json!({"stdout": "a", "interrupted": true})), None);
        assert_eq!(printed(&json!({})), None);
    }
}
