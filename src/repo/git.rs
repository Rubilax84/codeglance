//! The git commands codeglance runs, with argument arrays and through
//! `neutral_git`, so nothing a repository's own configuration names runs
//! on the way.

use crate::process::{self, Failure};
use crate::shown::echoed;
use anyhow::{Context, Result, bail};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub(crate) const GIT: &str = "git";
/// How long one git command of a command or tool call may take. A
/// repository can make git wait forever - a FIFO where its `.gitignore`
/// is - and every call waits on the scan; a real repository's status ends
/// long before.
pub const CALL_LIMIT: Duration = Duration::from_secs(30);
/// The same for a hook, which holds up the agent's own call: past it the
/// hook says nothing and the call runs as asked.
pub const HOOK_LIMIT: Duration = Duration::from_secs(4);
const MODE_REGULAR: &str = "100644";
const MODE_EXECUTABLE: &str = "100755";

pub struct IndexEntry {
    pub path: String,
    pub sha: String,
    pub stage: u8,
    /// Marked assume-unchanged or skip-worktree: git no longer compares the
    /// file on disk with this blob id, so the id may not be what is there.
    pub unwatched: bool,
    /// A regular file's mode; a symlink and a submodule are known but
    /// never read.
    pub regular: bool,
}

pub enum Change {
    Modified(String),
    Deleted(String),
    Untracked(String),
}

/// The `.git` directory a repository and all its worktrees share.
pub fn common_dir(dir: &Path, limit: Duration) -> Result<PathBuf> {
    let out = run_within(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        limit,
    )?;
    let text = String::from_utf8(out).context("the git directory is not UTF-8")?;
    Ok(PathBuf::from(text.trim_end_matches(['\n', '\r'])))
}

/// Every entry of the index with its blob id, symlinks and submodules
/// marked as not regular.
pub fn index_entries(root: &Path, limit: Duration) -> Result<Vec<IndexEntry>> {
    let out = run_within(root, &["ls-files", "-z", "-s", "-v"], limit)?;
    let mut entries = Vec::new();
    for record in records(&out) {
        let Some((meta, path)) = record.split_once('\t') else {
            continue;
        };
        let mut fields = meta.split(' ');
        let (Some(tag), Some(mode), Some(sha), Some(stage)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        entries.push(IndexEntry {
            path: path.to_owned(),
            sha: sha.to_owned(),
            stage: stage.parse().unwrap_or(0),
            unwatched: is_unwatched(tag),
            regular: mode == MODE_REGULAR || mode == MODE_EXECUTABLE,
        });
    }
    Ok(entries)
}

/// `ls-files -v` writes an assume-unchanged entry's tag in lower case and a
/// skip-worktree entry's as `S`.
fn is_unwatched(tag: &str) -> bool {
    tag == "S" || tag.chars().any(|c| c.is_ascii_lowercase())
}

/// How the working tree differs from the index: `Y` of porcelain v1 is the
/// index-to-worktree column, the one that says the index blob id is stale.
pub fn worktree_changes(root: &Path, limit: Duration) -> Result<Vec<Change>> {
    let out = run_within(
        root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=all",
        ],
        limit,
    )?;
    let mut changes = Vec::new();
    for record in records(&out) {
        let bytes = record.as_bytes();
        if bytes.len() < 4 {
            continue;
        }
        let path = record[3..].to_owned();
        match (bytes[0], bytes[1]) {
            (b'?', b'?') => changes.push(Change::Untracked(path)),
            (_, b'D') => changes.push(Change::Deleted(path)),
            (_, b' ') => {}
            _ => changes.push(Change::Modified(path)),
        }
    }
    Ok(changes)
}

/// NUL-separated records; a path that is not UTF-8 is skipped.
pub(crate) fn records(out: &[u8]) -> impl Iterator<Item = &str> {
    out.split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .filter_map(|record| std::str::from_utf8(record).ok())
}

/// Git in `dir`, run neutral (`neutral_git`); `Err` when it cannot be.
pub(crate) fn command(dir: &Path) -> Result<Command> {
    super::neutral_git::command(OsStr::new(GIT), dir)
}

/// Git in `dir` with `args`, for a command or tool call.
pub(crate) fn run(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    run_within(dir, args, CALL_LIMIT)
}

/// Git in `dir` with `args`, stopped past `limit`.
pub(crate) fn run_within(dir: &Path, args: &[&str], limit: Duration) -> Result<Vec<u8>> {
    output(command(dir)?, args, limit)
}

fn output(mut git: Command, args: &[&str], limit: Duration) -> Result<Vec<u8>> {
    git.args(args);
    let ended = match process::run_to_end(git, limit) {
        Ok(ended) => ended,
        Err(Failure::TimedOut) => bail!(
            "git {} took over {} s and was stopped",
            echoed(&args.join(" ")),
            limit.as_secs_f32()
        ),
        Err(Failure::NotStarted | Failure::Failed) => bail!("running git (is it installed?)"),
    };
    if !ended.success {
        bail!(
            "git {} failed: {}",
            echoed(&args.join(" ")),
            echoed(String::from_utf8_lossy(&ended.stderr).trim())
        );
    }
    Ok(ended.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regular_file::tests::{fifo, within_bound};

    /// Git opens a `.gitignore` to read it, and a FIFO there never ends.
    #[test]
    fn a_git_that_never_ends_is_stopped_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let init = output(command(&root).unwrap(), &["init", "-q"], CALL_LIMIT);
        assert!(init.is_ok(), "{init:?}");
        fifo(&root, ".gitignore");
        let status = within_bound(move || {
            let long = format!("codeglance.unused={}", "p".repeat(10_000));
            output(
                command(&root).unwrap(),
                &["-c", &long, "status", "--porcelain"],
                Duration::from_millis(500),
            )
        });
        let error = status
            .expect_err("a FIFO .gitignore never ends")
            .to_string();
        assert!(error.contains("was stopped"), "{error}");
        assert!(
            error.len() < 2 * crate::shown::ECHO_CHARS,
            "the pathspec cut short"
        );
    }

    #[test]
    fn a_failing_git_says_why_in_its_own_words() {
        let dir = tempfile::tempdir().unwrap();
        let error = run(dir.path(), &["rev-parse", "--verify", "HEAD"])
            .expect_err("no repository")
            .to_string();
        assert!(
            error.contains("git rev-parse --verify HEAD failed: fatal"),
            "{error}"
        );
    }

    /// What git repeats of an argument is cut short, on one line.
    #[test]
    fn a_failing_git_repeats_a_long_argument_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let init = output(command(dir.path()).unwrap(), &["init", "-q"], CALL_LIMIT);
        assert!(init.is_ok(), "{init:?}");
        let long = format!("x\n{}", "y".repeat(10_000));
        let error = run(dir.path(), &["cat-file", "-t", &long])
            .expect_err("no such object")
            .to_string();
        assert!(error.len() < 3 * crate::shown::ECHO_CHARS, "{error}");
        assert!(!error.contains('\n'), "{error}");
    }

    /// A file of either mode is read; a symlink is known and marked.
    #[test]
    fn plain_and_executable_files_are_regular_and_a_symlink_is_not() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let init = output(command(root).unwrap(), &["init", "-q"], CALL_LIMIT);
        assert!(init.is_ok(), "{init:?}");
        std::fs::write(root.join("a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(root.join("run.sh"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(root.join("run.sh"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::os::unix::fs::symlink("a.rs", root.join("link")).unwrap();
        let add = output(
            command(root).unwrap(),
            &["add", "a.rs", "run.sh", "link"],
            CALL_LIMIT,
        );
        assert!(add.is_ok(), "{add:?}");
        let regular: Vec<(String, bool)> = index_entries(root, CALL_LIMIT)
            .unwrap()
            .into_iter()
            .map(|entry| (entry.path, entry.regular))
            .collect();
        let expected = [("a.rs", true), ("link", false), ("run.sh", true)];
        assert_eq!(regular, expected.map(|(path, is)| (path.to_owned(), is)));
    }

    /// Git is not run where its configuration cannot be listed: the
    /// filters it names would not be emptied.
    #[test]
    fn a_git_whose_configuration_cannot_be_listed_is_not_run() {
        let dir = tempfile::tempdir().unwrap();
        let init = output(command(dir.path()).unwrap(), &["init", "-q"], CALL_LIMIT);
        assert!(init.is_ok(), "{init:?}");
        std::fs::write(dir.path().join(".git/config"), "[core\n").unwrap();
        let error = run(dir.path(), &["status"])
            .expect_err("refused")
            .to_string();
        assert!(error.contains("so git is not run"), "{error}");
    }

    #[test]
    fn a_git_that_cannot_be_started_is_said_so() {
        let missing = tempfile::tempdir().unwrap().path().join("git");
        let error = output(Command::new(missing), &["status"], CALL_LIMIT)
            .expect_err("no such program")
            .to_string();
        assert_eq!(error, "running git (is it installed?)");
    }
}
