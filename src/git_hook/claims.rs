//! The claims that hold against a commit: those on the board of the
//! repository and on the board of every worktree of it, since each
//! checkout has a board of its own (keyed by its path) while a claim names
//! a path from the top level, the same in all of them. The committer's
//! own claims are set aside; a board that cannot be read is named, so the
//! gate can let the commit go and say why.

use super::committer::Committer;
use crate::board::{Board, Entry, alive, open_claims};
use crate::process;
use crate::repo::HOOK_LIMIT;
use crate::repo::neutral_git;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const WORKTREE_LIST: &[&str] = &["worktree", "list", "--porcelain", "-z"];
/// How a record of the list names a worktree's top level.
const WORKTREE_FIELD: &str = "worktree ";

/// An open claim of someone else, and the checkout whose board holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub claim: Entry,
    pub worktree: PathBuf,
}

#[derive(Debug, Default)]
pub struct Found {
    pub held: Vec<Held>,
    /// The boards that are there but could not be read, each with why.
    pub unread: Vec<String>,
}

/// `root` first, then every other worktree git lists for it; `root` alone
/// when git cannot say.
pub fn checkouts(git: &OsStr, root: &Path) -> Vec<PathBuf> {
    let listed = neutral_git::command(git, root)
        .ok()
        .and_then(|mut command| {
            command.args(WORKTREE_LIST);
            process::output(command, HOOK_LIMIT)
        });
    let mut all = vec![root.to_path_buf()];
    for path in listed.as_deref().map(worktrees).unwrap_or_default() {
        if !all.iter().any(|known| same(known, &path)) {
            all.push(path);
        }
    }
    all
}

/// The top level each record of `git worktree list --porcelain -z` names.
fn worktrees(listed: &str) -> Vec<PathBuf> {
    listed
        .split('\0')
        .filter_map(|field| field.strip_prefix(WORKTREE_FIELD))
        .map(PathBuf::from)
        .collect()
}

fn same(one: &Path, other: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    real(one) == real(other)
}

/// The claims open at `now` on the boards (in `boards`) of `checkouts`
/// that are not `committer`'s.
pub fn held(boards: &Path, checkouts: &[PathBuf], committer: &Committer, now: u64) -> Found {
    let mut found = Found::default();
    for checkout in checkouts {
        let board = Board::new(boards, checkout);
        let entries = match board.read_entries() {
            Ok(entries) => entries,
            Err(error) => {
                found.unread.push(format!(
                    "the board of {} could not be read: {error}",
                    checkout.display()
                ));
                continue;
            }
        };
        let marks = board.marks();
        found.held.extend(
            open_claims(&entries, now, alive)
                .into_iter()
                .filter(|claim| !committer.owns(claim, &marks))
                .map(|claim| Held {
                    claim,
                    worktree: checkout.clone(),
                }),
        );
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_each_worktree_once_and_nothing_else() {
        let listed = "worktree /a\0HEAD 1234\0branch refs/heads/main\0\0worktree /a b/c\0HEAD 5\0detached\0\0";
        assert_eq!(
            worktrees(listed),
            [PathBuf::from("/a"), PathBuf::from("/a b/c")]
        );
        assert!(worktrees("").is_empty());
    }
}
