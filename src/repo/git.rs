//! The two git commands a scan needs, run with argument arrays.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

const MODE_REGULAR: &str = "100644";
const MODE_EXECUTABLE: &str = "100755";

pub struct IndexEntry {
    pub path: String,
    pub sha: String,
    pub stage: u8,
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
    let out = run(root, &["ls-files", "-z", "-s"])?;
    let mut entries = Vec::new();
    for record in records(&out) {
        let Some((meta, path)) = record.split_once('\t') else {
            continue;
        };
        let mut fields = meta.split(' ');
        let (Some(mode), Some(sha), Some(stage)) = (fields.next(), fields.next(), fields.next())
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
        });
    }
    Ok(entries)
}

/// How the working tree differs from the index: `Y` of porcelain v1 is the
/// index-to-worktree column, the one that says the index blob id is stale.
pub fn worktree_changes(root: &Path) -> Result<Vec<Change>> {
    let out = run(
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

pub(crate) fn run(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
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
