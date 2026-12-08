//! What a commit would take, asked of git: the lines it touches in each
//! file (`git diff -U0`, staged or of the working tree, and the new files
//! it stages whole, by `git ls-files --others`), and the files as
//! the commit has them, for where a claimed symbol stands in them. Argv
//! only, git run neutral (`neutral_git`), and an end to the waiting;
//! whatever fails is no answer.

use super::commit::Take;
use crate::board::Source;
use crate::diff::{Hunks, Lines, touched};
use crate::outlines::MAX_PARSE_BYTES;
use crate::process;
use crate::repo::neutral_git::{self, DIFF_OPTIONS};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// How long one git call may take: past it the commit runs as asked.
const GIT_TIMEOUT: Duration = Duration::from_secs(4);
/// Before every diff: the paths come from the top level, plain, never
/// renamed.
const DIFF: &[&str] = &["-c", "core.quotePath=false", "diff"];
const DIFF_FORMAT: &[&str] = &[
    "-U0",
    "--no-color",
    "--no-renames",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];
/// The new files git does not ignore, named from the top level.
const UNTRACKED: &[&str] = &[
    "ls-files",
    "-z",
    "--others",
    "--exclude-standard",
    "--full-name",
];
/// The staged changes, and the working tree's against the last commit.
const STAGED: &str = "--cached";
const AGAINST_HEAD: &str = "HEAD";
const END_OF_OPTIONS: &str = "--";

/// The git program the guard runs.
pub struct Git {
    program: OsString,
}

impl Git {
    pub fn new(program: OsString) -> Self {
        Git { program }
    }

    fn command(&self, dir: &Path) -> Command {
        neutral_git::command(&self.program, dir)
    }

    /// The lines `take`, run in `dir`, touches in each file, by its path
    /// from the top level; `None` when git cannot say. The new files among
    /// a take's paths are whole, as a `git add` of them stages them.
    pub fn touched(&self, dir: &Path, take: &Take) -> Option<Hunks> {
        match take {
            Take::Staged => self.diff(dir, STAGED, &[]),
            Take::Worktree(paths) => {
                let mut hunks = self.diff(dir, AGAINST_HEAD, paths)?;
                if !paths.is_empty() {
                    hunks.extend(self.untracked(dir, paths).unwrap_or_default());
                }
                Some(hunks)
            }
            Take::Untracked => self.untracked(dir, &[]),
        }
    }

    fn diff(&self, dir: &Path, against: &str, paths: &[String]) -> Option<Hunks> {
        let mut git = self.command(dir);
        git.args(DIFF).args(DIFF_OPTIONS).args(DIFF_FORMAT);
        git.args([against, END_OF_OPTIONS]).args(paths);
        process::output(git, GIT_TIMEOUT).map(|diff| touched(&diff))
    }

    /// The new files of `paths` (every one without paths), each whole.
    fn untracked(&self, dir: &Path, paths: &[String]) -> Option<Hunks> {
        let mut git = self.command(dir);
        git.args(UNTRACKED).arg(END_OF_OPTIONS).args(paths);
        let listed = process::output(git, GIT_TIMEOUT)?;
        Some(
            crate::repo::git::records(listed.as_bytes())
                .map(|path| (path.to_owned(), vec![Lines::WHOLE]))
                .collect(),
        )
    }

    /// The files of the index of the repository at `root`.
    pub fn index(&self, root: &Path) -> Index<'_> {
        Index {
            git: self,
            root: root.to_path_buf(),
        }
    }
}

/// The staged files: what a commit of the index holds.
pub struct Index<'a> {
    git: &'a Git,
    root: PathBuf,
}

impl Source for Index<'_> {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let mut git = self.git.command(&self.root);
        git.args(["cat-file", "blob", &format!(":{path}")]);
        let blob = process::output(git, GIT_TIMEOUT)?;
        (blob.len() <= MAX_PARSE_BYTES).then(|| blob.into_bytes())
    }
}
