//! One commit a command line makes, as read from it: where it runs, what
//! it names and what the line staged before it; and the diffs that
//! together hold what it takes.

use std::path::PathBuf;

/// What one diff of a commit is: the staged changes; the working tree's
/// against the last commit, of `paths` when it names any, the new files
/// among them whole; or every new file, whole.
#[derive(Debug, PartialEq, Eq)]
pub enum Take {
    Staged,
    Worktree(Vec<String>),
    Untracked,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Commit {
    /// Where git runs it, absolute when the line starts at an absolute
    /// directory.
    pub dir: PathBuf,
    /// `-a`, or a `git add -u` before it: every tracked file's changes.
    pub all: bool,
    /// `-i`: the named paths with the staged changes, not instead of them.
    pub include: bool,
    /// The paths it commits as they are in the working tree (absolute).
    pub paths: Vec<String>,
    /// The paths a `git add` before it stages (absolute).
    pub added: Vec<String>,
    /// A `git add -A` before it: every file's changes, new files too.
    pub added_every: bool,
    /// Its paths are in a list it could not read (stdin, too long): what
    /// it takes is not known, so it is let run.
    pub unknown: bool,
}

impl Commit {
    /// The diffs that together hold all it takes.
    pub fn takes(&self) -> Vec<Take> {
        if self.unknown {
            return Vec::new();
        }
        let named = !self.paths.is_empty();
        let whole = self.all || self.added_every;
        let mut takes = Vec::new();
        if (!named || self.include) && !whole {
            takes.push(Take::Staged);
        }
        if named {
            takes.push(Take::Worktree(self.paths.clone()));
        }
        if named && !self.include {
            return takes;
        }
        if whole {
            takes.push(Take::Worktree(Vec::new()));
        }
        if self.added_every {
            takes.push(Take::Untracked);
        }
        if !self.added.is_empty() {
            takes.push(Take::Worktree(self.added.clone()));
        }
        takes
    }
}
