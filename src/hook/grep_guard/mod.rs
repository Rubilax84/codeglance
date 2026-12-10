//! `PreToolUse`: a grep in Bash that looks for where a name is defined
//! (`grep -rn "class OrdersService" src`, `rg "fn total"`) is refused when
//! codeglance knows where, and the refusal is the answer: the definitions
//! of that name under the grep's path, as find_symbol lists them. The
//! agent gets in one line what the grep would have told it in a page.
//!
//! It refuses only a grep that is the whole command and asks only for the
//! place: then the refusal is the answer and costs no call made again. A
//! grep among other commands runs, since the refusal would have the agent
//! send the rest again, one more model response that reads the whole
//! context; so does a grep that asks for the lines around each match (`-A`,
//! `-B`, `-C`), whose lines are what a read of the definition would print.
//!
//! It refuses only with an answer. A command it cannot read, a pattern
//! that names no one definition, a path outside a repository or one git
//! ignores, a repository beyond the session's reach (`Reach`: the refusal
//! comes before the user is asked, so it would hand that repository over), a path holding source in a language it does not outline that
//! names it (Python, Go: the grep would find definitions there too; SQL
//! only for a function or a type), a name nothing it outlines defines as
//! the keyword says (a `type of` where only a method `of` is), a grep of
//! several paths one of which defines no such name (`src docs`: the text
//! may still be there) - each runs as asked. A filter naming the files searched (`--include`, `-g`, `-t`)
//! narrows the answer to them. A grep for the bare name, every use, is
//! never judged. A grep of named files for a name more files define than
//! read_symbol shows (`mod tests`) runs; one for another name is answered
//! with the read of that file (`--in`). The answer lists what the outlines
//! hold, so a definition they miss (a class inside a function) is not in
//! it: a refused grep made again right after runs, once. A pattern that
//! ends at the name is answered with the longer names that start with it
//! too; a grep that ignores case, or names more than `MOST_PATHS` paths,
//! runs. Each repository is scanned once a call. A grep that searches a
//! folder's ignored files too (`grep -r`, `rg -u`) is answered with a line
//! saying those were not searched.

mod answer;
mod command;
mod files;
mod known;
mod pattern;
mod program;

use super::board_memory::Memory;
use super::hatch::Hatch;
use super::{BASH_TOOL, home};
pub use answer::MOST_PATHS;
use answer::answer;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The guard's name for the refused calls it keeps.
const REFUSED_FILE: &str = "grep-refused";
/// Said at the end of a refusal that can be made again.
const WAY_PAST: &str = "If the grep must run as written, make this same call again and it runs.";

pub struct GrepGuard {
    /// The folder sessions keep their own files in; without an absolute
    /// one a refusal has no way past it.
    sessions: PathBuf,
}

impl GrepGuard {
    pub fn new(sessions: PathBuf) -> Self {
        GrepGuard { sessions }
    }

    /// Why the Bash call of this `PreToolUse` event should not run, with
    /// what it was after; `None` to let it run.
    pub fn refusal(&self, event: &Value) -> Option<String> {
        if event["tool_name"].as_str() != Some(BASH_TOOL) {
            return None;
        }
        let command = event["tool_input"]["command"].as_str()?;
        let cwd = Path::new(event["cwd"].as_str()?);
        let answer = command::searches(command, home().as_deref())
            .iter()
            .filter(|search| search.alone && !search.context)
            .find_map(|search| answer(search, cwd))?;
        let memory = self
            .sessions
            .is_absolute()
            .then(|| Memory::of(&self.sessions, event))
            .flatten();
        let Some(memory) = memory else {
            return Some(answer);
        };
        let hatch = Hatch::new(&memory, REFUSED_FILE);
        if hatch.take(event) {
            return None;
        }
        hatch.open(event);
        Some(format!("{answer} {WAY_PAST}"))
    }
}
