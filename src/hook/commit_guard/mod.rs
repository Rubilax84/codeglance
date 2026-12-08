//! `PreToolUse`: a `git commit` in Bash that would take changes in what
//! another agent working now claimed on the board - a file, or a symbol of
//! it whose lines the changes cross (`board::overlap`) - is refused once,
//! naming who claimed what and why. Made again, the same call runs: the
//! board is a word between agents, not a lock.
//!
//! It only ever refuses or stays silent: a line that makes no commit, a
//! repository without a board, a board without others' open claims, a git
//! that fails or takes too long - all run as asked. An agent's own claims
//! (its name on the board, or its session) never stop it, nor do claims
//! whose time ran out or whose process ended.
//!
//! The cost: a substring check for any Bash call; for one that mentions
//! `commit`, a parse of the line, a look for the repository's top level
//! (no git) and a read of its board when it has one. Only when others
//! hold open claims does git run: one `git diff -U0` (two when a `git
//! add` in the line stages more), and one `git cat-file` for each staged
//! file a claim of one of its symbols is judged in.

mod changes;
mod command;
mod commit;
mod pathspec;

#[cfg(test)]
mod tests;

use super::board_memory::Memory;
use super::hatch::Hatch;
use super::{BASH_TOOL, home};
use crate::board::{
    Board, Entry, ORIENTATION, Outlined, Symbols, Worktree, alive, hits, in_file, open_claims,
    session_id,
};
use crate::repo::Repo;
use changes::Git;
use command::commits;
use commit::{Commit, Take};
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What a command must hold to be read as a commit at all.
const COMMIT_WORD: &str = "commit";
/// Where the call refused last is kept.
const REFUSED_FILE: &str = "commit-refused";
const SESSION_ID: &str = "session_id";
/// As much of a claim's why as the refusal shows.
const WHY_CHARS: usize = 200;

pub struct CommitGuard {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
    /// The folder of every repository's board.
    boards: PathBuf,
    git: Git,
}

/// Who makes the call, as the board knows the claims that are its own.
struct Own {
    name: Option<String>,
    session: Option<String>,
}

impl Own {
    fn holds(&self, claim: &Entry) -> bool {
        self.name.as_deref() == Some(claim.by.as_str())
            || (self.session.is_some() && claim.session == self.session)
    }
}

impl CommitGuard {
    pub fn standard(sessions: PathBuf, boards: PathBuf) -> Self {
        CommitGuard::new(sessions, boards, "git".into())
    }

    fn new(sessions: PathBuf, boards: PathBuf, git: OsString) -> Self {
        CommitGuard {
            sessions,
            boards,
            git: Git::new(git),
        }
    }

    /// Why the Bash call of this `PreToolUse` event should not run at
    /// `now`, or `None` to let it run.
    pub fn refusal(&self, event: &Value, now: u64) -> Option<String> {
        if event["tool_name"].as_str() != Some(BASH_TOOL) {
            return None;
        }
        let command = event["tool_input"]["command"].as_str()?;
        if !command.contains(COMMIT_WORD) {
            return None;
        }
        let cwd = Path::new(event["cwd"].as_str()?);
        let commits = commits(command, cwd, home().as_deref());
        if commits.is_empty() {
            return None;
        }
        // Without a place to keep the refusal there is no way past it.
        let memory = self
            .sessions
            .is_absolute()
            .then(|| Memory::of(&self.sessions, event))??;
        let own = Own {
            name: memory.own_name(),
            session: event[SESSION_ID].as_str().and_then(session_id),
        };
        let held: Vec<(&Commit, PathBuf, Vec<Entry>)> = commits
            .iter()
            .filter_map(|commit| {
                let root = Repo::toplevel(&commit.dir).ok()?;
                let claims = self.others_claims(&root, &own, now);
                (!claims.is_empty()).then_some((commit, root, claims))
            })
            .collect();
        if held.is_empty() {
            return None;
        }
        let hatch = Hatch::new(&memory, REFUSED_FILE);
        if hatch.take(event) {
            return None;
        }
        let met: Vec<String> = held
            .iter()
            .flat_map(|(commit, root, claims)| self.met(commit, root, claims))
            .fold(Vec::new(), |mut once, line| {
                if !once.contains(&line) {
                    once.push(line);
                }
                once
            });
        if met.is_empty() {
            return None;
        }
        hatch.open(event);
        Some(refusal(&met))
    }

    /// The open claims on the board of the repository at `root` that are
    /// not `own`; none without a board.
    fn others_claims(&self, root: &Path, own: &Own, now: u64) -> Vec<Entry> {
        let board = Board::new(&self.boards, root);
        if !board.dir().is_dir() {
            return Vec::new();
        }
        open_claims(&board.entries(), now, alive)
            .into_iter()
            .filter(|claim| !own.holds(claim))
            .collect()
    }

    /// The `claims` the changes `commit` takes meet, one line each; each
    /// diff's lines are placed in the files as that diff has them.
    fn met(&self, commit: &Commit, root: &Path, claims: &[Entry]) -> Vec<String> {
        let mut met = Vec::new();
        for take in commit.takes() {
            let Some(touched) = self.git.touched(&commit.dir, &take) else {
                continue;
            };
            let symbols: Box<dyn Symbols + '_> = match take {
                Take::Staged => Box::new(Outlined::new(self.git.index(root))),
                Take::Worktree(_) | Take::Untracked => {
                    Box::new(Outlined::new(Worktree(root.to_path_buf())))
                }
            };
            for (path, changed) in &touched {
                if claims.iter().any(|claim| in_file(claim, path)) {
                    met.extend(
                        hits(claims, path, changed, symbols.as_ref())
                            .iter()
                            .map(|hit| hit.line(WHY_CHARS)),
                    );
                }
            }
        }
        met
    }
}

fn refusal(met: &[String]) -> String {
    format!(
        "This commit takes changes in what other agents working now claimed on the board: {}. \
         Commit the rest without those files, or ask them on the board; run the same command \
         again to commit anyway. {ORIENTATION}",
        met.join("; ")
    )
}
