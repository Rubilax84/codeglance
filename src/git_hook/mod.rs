//! Git's own hooks: `codeglance hook pre-commit` refuses a commit that
//! stages changes in what another agent claimed on the board, and
//! `codeglance hook install-git` puts it in the repository's hooks.
//!
//! Unlike the agent hook (`hook::commit_guard`), which a harness asks
//! before an agent's Bash call and which lets the same call through the
//! second time, this one is git's: it stops every commit that meets a
//! claim, whoever makes it, until the claim ends or is released. Its
//! refusal never suggests `--no-verify`: an agent takes that for leave to
//! go past it, and some projects forbid it. It reads the board of the
//! repository and of every worktree of it (`claims`), sets the
//! committer's own claims aside (`committer`), and places the staged
//! lines against what each claim names, a symbol's lines included
//! (`board::hits`).
//!
//! It fails open: a board that cannot be read, no home directory, a git
//! that cannot say what is staged - the commit goes, with a warning.
//! The cost: one `ps`, one `git worktree list` and a read of each
//! worktree's board; only when others hold open claims, one `git diff
//! --cached -U0` and a `git cat-file` for each staged file a claim of one
//! of its symbols is placed in.

mod claims;
mod committer;
mod install;
mod when;

pub use crate::hook::commit_guard::INDEX_FILE_ENV;
pub use claims::{Found, Held, checkouts, held};
pub use committer::{AS_ENV, Committer};
pub use install::{HOOK_MARK, Installed, REFUSED_STATUS, install};

use crate::board::{ORIENTATION, Outlined, hits, in_file};
use crate::hook::commit_guard::{Git, Take};
use crate::repo::Repo;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// As much of a claim's why as the refusal shows.
const WHY_CHARS: usize = 200;

/// What the gate says of a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It goes, nothing to say.
    Allow,
    /// It goes, and this is why the board could not be asked.
    Warn(String),
    /// It is refused, for this.
    Refuse(String),
}

pub struct PreCommit {
    /// The folder of every repository's board; `None` without a home.
    boards: Option<PathBuf>,
    git: OsString,
    committer: Committer,
    /// The index git handed the hook (`GIT_INDEX_FILE`), relative to the
    /// top level or absolute; `None`: the repository's own.
    index_file: Option<PathBuf>,
}

impl PreCommit {
    pub fn new(boards: Option<PathBuf>, git: OsString, committer: Committer) -> PreCommit {
        PreCommit {
            boards,
            git,
            committer,
            index_file: None,
        }
    }

    /// The same gate, judging what the index at `file` stages: the one git
    /// hands its hook, a temporary one for `commit -a` and `commit <path>`.
    pub fn with_index_file(self, file: Option<PathBuf>) -> PreCommit {
        PreCommit {
            index_file: file,
            ..self
        }
    }

    /// The commit git is about to make in `dir`, judged at `now`.
    pub fn verdict(&self, dir: &Path, now: u64) -> Verdict {
        let Some(boards) = &self.boards else {
            return warn(&["no home directory, so no board to read".to_owned()]);
        };
        let Ok(root) = Repo::toplevel(dir) else {
            return warn(&["not inside a git repository".to_owned()]);
        };
        let found = held(boards, &checkouts(&self.git, &root), &self.committer, now);
        if found.held.is_empty() {
            return warn(&found.unread);
        }
        let index_file = self.index_file.as_ref().map(|file| root.join(file));
        let git = Git::new(self.git.clone()).with_index_file(index_file);
        let Some(staged) = git.touched(&root, &Take::Staged) else {
            let mut why = found.unread;
            why.push("git could not say what the commit stages".to_owned());
            return warn(&why);
        };
        let claims: Vec<_> = found.held.iter().map(|held| held.claim.clone()).collect();
        let symbols = Outlined::new(git.index(&root));
        let mut met = Vec::new();
        for (path, changed) in &staged {
            if !claims.iter().any(|claim| in_file(claim, path)) {
                continue;
            }
            for hit in hits(&claims, path, changed, &symbols) {
                let at = claims
                    .iter()
                    .position(|claim| std::ptr::eq(claim, hit.claim));
                let held = at.map(|at| &found.held[at]);
                let line = format!("- {}{}", hit.line(WHY_CHARS), ends(held, &root, now));
                if !met.contains(&line) {
                    met.push(line);
                }
            }
        }
        match met.is_empty() {
            true => warn(&found.unread),
            false => Verdict::Refuse(refusal(&met)),
        }
    }
}

/// ` · until 2026-12-09 14:05 UTC (40 min left)`, and the worktree whose
/// board holds the claim when it is not the committer's.
fn ends(held: Option<&Held>, root: &Path, now: u64) -> String {
    let Some(held) = held else {
        return String::new();
    };
    let until = held.claim.until.map_or(String::new(), |until| {
        format!(" · until {}", when::until(until, now))
    });
    let elsewhere = match held.worktree.as_path() == root {
        true => String::new(),
        false => format!(" · in the worktree {}", held.worktree.display()),
    };
    format!("{until}{elsewhere}")
}

fn warn(why: &[String]) -> Verdict {
    match why.is_empty() {
        true => Verdict::Allow,
        false => Verdict::Warn(format!(
            "codeglance: the board was not checked, the commit goes: {}",
            why.join("; ")
        )),
    }
}

fn refusal(met: &[String]) -> String {
    format!(
        "codeglance: this commit stages changes in what other agents claimed on the board:\n{}\n\
         Unstage those files (git restore --staged <file>), ask on the board (codeglance board), \
         or wait for the claim to end. If the claim is yours, set {AS_ENV} to your name on the \
         board. {ORIENTATION}",
        met.join("\n")
    )
}
