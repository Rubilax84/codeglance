//! `PreToolUse`: a `git diff`, `git show` or `gh pr diff` in Bash that
//! would print a large diff whole is refused, and the refusal lists the
//! files it changes, the lockfiles and generated ones among them marked as
//! not worth reading. Agents print whole diffs and pay for every line of
//! them, a lockfile's included.
//!
//! Only a diff that is the whole output counts: one piped on, redirected,
//! restricted to paths or printed as a stat, a line with other commands in
//! it, an option that could run a program - all run as asked, as does a
//! diff that cannot be measured (git fails, GitHub is out of reach or
//! slower than three seconds), a diff of a repository beyond the session's
//! reach (`Reach`) or of a pull request of a repository named with `-R`.
//! A refused call made again runs.
//!
//! The cost: a name check for another tool, a parse of the command line
//! for another Bash call, and for a diff one `git diff --shortstat` (or one
//! `gh pr view`); a diff over the limit adds one `git diff --stat`.

mod command;
mod measure;
mod message;

#[cfg(test)]
mod tests;

use super::board_memory::Memory;
use super::command_paths::CommandPaths;
use super::hatch::Hatch;
use super::{BASH_TOOL, home};
use crate::repo::Repo;
use crate::roots::Reach;
use command::Diff;
use measure::Measurer;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The most changed lines (insertions and deletions) a diff may print
/// whole.
pub const LARGE_DIFF_LINES: usize = 400;
/// Where the call refused last is kept.
const REFUSED_FILE: &str = "diff-refused";

pub struct DiffGuard {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
    measurer: Measurer,
}

impl DiffGuard {
    pub fn standard(sessions: PathBuf) -> Self {
        DiffGuard::new(sessions, Measurer::standard())
    }

    fn new(sessions: PathBuf, measurer: Measurer) -> Self {
        DiffGuard { sessions, measurer }
    }

    /// Why the Bash call of this `PreToolUse` event should not run, or
    /// `None` to let it run.
    pub fn refusal(&self, event: &Value) -> Option<String> {
        if event["tool_name"].as_str() != Some(BASH_TOOL) {
            return None;
        }
        let command = event["tool_input"]["command"].as_str()?;
        let cwd = Path::new(event["cwd"].as_str()?);
        let diff = command::diff(command, cwd, home().as_deref())?;
        let root = reached(&diff, cwd)?;
        // Without a place to keep the refusal there is no way past it.
        let memory = self
            .sessions
            .is_absolute()
            .then(|| Memory::of(&self.sessions, event))??;
        let hatch = Hatch::new(&memory, REFUSED_FILE);
        if hatch.take(event) {
            return None;
        }
        let overview = self.measurer.larger_than(&diff, LARGE_DIFF_LINES)?;
        hatch.open(event);
        // The files are listed for `git diff -- <path>`, run from the cwd.
        let paths = CommandPaths::of(event);
        let named = |path: &str| paths.named(&root, path);
        Some(message::refusal(&diff, &overview, LARGE_DIFF_LINES, named))
    }
}

/// The top level of the repository `diff` is of, when it is within the
/// reach of the session at `cwd`: the list of files it changes comes
/// before the user is asked anything. A pull request of a repository it
/// names (`-R`) is of none here, so never.
fn reached(diff: &Diff, cwd: &Path) -> Option<PathBuf> {
    if matches!(diff, Diff::Pr(pr) if !pr.repo.is_empty()) {
        return None;
    }
    let root = Repo::toplevel(diff.dir()).ok()?;
    Reach::of_cwd(cwd)?.holds(&root).then_some(root)
}
