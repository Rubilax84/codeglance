//! What a commit would take, asked of git: the lines it touches in each
//! file (`git diff -U0`, staged or of the working tree, and the new files
//! it stages whole, by `git ls-files --others`), and the files as
//! the commit has them, for where a claimed symbol stands in them. Argv
//! only, no external diff or text conversion, and an end to the waiting;
//! whatever fails is no answer.

use super::commit::Take;
use crate::board::Source;
use crate::diff::{Hunks, Lines, touched};
use crate::hook::diff_guard::process;
use crate::outlines::MAX_PARSE_BYTES;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long one git call may take: past it the commit runs as asked.
const GIT_TIMEOUT: Duration = Duration::from_secs(4);
/// Before every diff: no program the repository names runs, and the paths
/// come from the top level, plain, never renamed.
const DIFF: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.quotePath=false",
    "diff",
    "-U0",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];
/// The new files git does not ignore, named from the top level.
const UNTRACKED: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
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
        let mut args: Vec<String> = DIFF.iter().map(|arg| (*arg).to_owned()).collect();
        args.extend([against.to_owned(), END_OF_OPTIONS.to_owned()]);
        args.extend(paths.iter().cloned());
        process::output(&self.program, &args, dir, GIT_TIMEOUT).map(|diff| touched(&diff))
    }

    /// The new files of `paths` (every one without paths), each whole.
    fn untracked(&self, dir: &Path, paths: &[String]) -> Option<Hunks> {
        let mut args: Vec<String> = UNTRACKED.iter().map(|arg| (*arg).to_owned()).collect();
        args.push(END_OF_OPTIONS.to_owned());
        args.extend(paths.iter().cloned());
        let listed = process::output(&self.program, &args, dir, GIT_TIMEOUT)?;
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
        let args = [
            "-c".to_owned(),
            "core.fsmonitor=false".to_owned(),
            "cat-file".to_owned(),
            "blob".to_owned(),
            format!(":{path}"),
        ];
        let blob = process::output(&self.git.program, &args, &self.root, GIT_TIMEOUT)?;
        (blob.len() <= MAX_PARSE_BYTES).then(|| blob.into_bytes())
    }
}
