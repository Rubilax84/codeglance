//! The git commands codeglance runs, with argument arrays and with nothing
//! a repository's own configuration names run on the way: these commands
//! run on any folder an agent reads or greps, a downloaded one included.

use anyhow::{Context, Result, bail};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MODE_REGULAR: &str = "100644";
const MODE_EXECUTABLE: &str = "100755";

pub struct IndexEntry {
    pub path: String,
    pub sha: String,
    pub stage: u8,
    /// Marked assume-unchanged or skip-worktree: git no longer compares the
    /// file on disk with this blob id, so the id may not be what is there.
    pub unwatched: bool,
}

pub enum Change {
    Modified(String),
    Deleted(String),
    Untracked(String),
}

pub fn toplevel(start: &Path) -> Result<PathBuf> {
    let out = run(start, &["rev-parse", "--show-toplevel"])
        .with_context(|| format!("`{}` is not inside a git repository", start.display()))?;
    let text = String::from_utf8(out).context("the repository path is not UTF-8")?;
    Ok(PathBuf::from(text.trim_end_matches(['\n', '\r'])))
}

/// The `.git` directory a repository and all its worktrees share.
pub fn common_dir(dir: &Path) -> Result<PathBuf> {
    let out = run(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let text = String::from_utf8(out).context("the git directory is not UTF-8")?;
    Ok(PathBuf::from(text.trim_end_matches(['\n', '\r'])))
}

/// Regular files in the index with their blob ids; symlinks and
/// submodules are left out.
pub fn index_entries(root: &Path) -> Result<Vec<IndexEntry>> {
    let out = run(root, &["ls-files", "-z", "-s", "-v"])?;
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
        if mode != MODE_REGULAR && mode != MODE_EXECUTABLE {
            continue;
        }
        entries.push(IndexEntry {
            path: path.to_owned(),
            sha: sha.to_owned(),
            stage: stage.parse().unwrap_or(0),
            unwatched: is_unwatched(tag),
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
pub fn worktree_changes(root: &Path) -> Result<Vec<Change>> {
    let out = run_hashing(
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

/// A git command in `dir`. A repository's `.git/config` can name a program
/// for git to run whenever it reads the index (`core.fsmonitor`), so that
/// is switched off for every command.
pub(crate) fn command(dir: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C")
        .arg(dir)
        .args(["-c", "core.fsmonitor=false"])
        .stdin(Stdio::null());
    git
}

pub(crate) fn run(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    output(command(dir), args)
}

/// For a command that hashes files on disk (`status`, `diff` against the
/// working tree): those pass through the clean or process filter the
/// repository configures for them, a program of its choosing, so every
/// filter it names is emptied first, which git takes as no filter, and
/// made optional, since git refuses to go on without a required one.
pub(crate) fn run_hashing(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut git = command(dir);
    let from = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|count| count.parse::<usize>().ok())
        .unwrap_or(0);
    let neutral: Vec<(String, &str)> = filters(dir)
        .iter()
        .flat_map(|filter| {
            FILTER_PROGRAMS
                .iter()
                .map(move |program| (format!("{filter}.{program}"), ""))
                .chain([(format!("{filter}.required"), "false")])
        })
        .collect();
    for (i, (key, value)) in neutral.iter().enumerate() {
        git.env(format!("GIT_CONFIG_KEY_{}", from + i), key)
            .env(format!("GIT_CONFIG_VALUE_{}", from + i), value);
    }
    git.env("GIT_CONFIG_COUNT", (from + neutral.len()).to_string());
    output(git, args)
}

/// The keys of a filter driver that name a program.
const FILTER_PROGRAMS: [&str; 3] = ["clean", "smudge", "process"];

/// The filter drivers configured at any level, as `filter.<name>`.
fn filters(dir: &Path) -> BTreeSet<String> {
    let keys = run(
        dir,
        &[
            "config",
            "--name-only",
            "-z",
            "--get-regexp",
            r"^filter\..+\.(clean|smudge|process|required)$",
        ],
    )
    .unwrap_or_default();
    records(&keys)
        .filter_map(|key| key.rsplit_once('.'))
        .map(|(filter, _)| filter.to_owned())
        .collect()
}

fn output(mut git: Command, args: &[&str]) -> Result<Vec<u8>> {
    let output = git
        .args(args)
        .output()
        .context("running git (is it installed?)")?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}
