//! What a change touched since a git ref: the lines each file gained, as
//! `git diff -U0` reports them, and the untracked files, whole.

use crate::repo::git;
use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;
use std::path::Path;

/// Lines `start..=end` of the working tree file, 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lines {
    pub start: usize,
    pub end: usize,
}

impl Lines {
    /// A file git does not track yet: every line is new.
    pub const WHOLE: Lines = Lines {
        start: 1,
        end: usize::MAX,
    };

    pub fn overlaps(&self, start: usize, end: usize) -> bool {
        self.start <= end && start <= self.end
    }
}

/// Each changed path with the lines it gained since `reference`.
pub type Hunks = BTreeMap<String, Vec<Lines>>;

/// The lines every file gained between `reference` and the working tree,
/// untracked files included. The ref is resolved to a commit first, so
/// nothing a caller typed reaches `git diff` as an option.
pub fn since(root: &Path, reference: &str) -> Result<Hunks> {
    let commit = resolve(root, reference)?;
    let out = git::run_hashing(
        root,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "-U0",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &commit,
            "--",
        ],
    )?;
    let mut hunks = parse(&String::from_utf8_lossy(&out));
    let untracked = git::run(root, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    for path in git::records(&untracked) {
        hunks.insert(path.to_owned(), vec![Lines::WHOLE]);
    }
    Ok(hunks)
}

/// A ref starting with `-` would be read as an option, so it is refused
/// before git sees it.
pub fn resolve(root: &Path, reference: &str) -> Result<String> {
    let reference = reference.trim();
    if reference.is_empty() || reference.starts_with('-') {
        bail!("`{reference}` is not a git ref: give a branch, tag or commit such as origin/dev");
    }
    let spec = format!("{reference}^{{commit}}");
    let out = git::run(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ],
    )
    .with_context(|| format!("`{reference}` is not a commit in this repository"))?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

/// The new-side ranges of a unified diff, by the `+++ b/<path>` before
/// them (git ends a name holding a space with a tab); a deletion (`+c,0`)
/// gains no line and a deleted file (`+++ /dev/null`) has no path.
pub fn parse(diff: &str) -> Hunks {
    let mut hunks = Hunks::new();
    let mut current: Option<String> = None;
    for line in diff.lines() {
        if let Some(target) = line.strip_prefix("+++ ") {
            let target = target.trim_end_matches('\t');
            current = target.strip_prefix("b/").map(str::to_owned);
        } else if let (Some(path), Some(header)) = (&current, line.strip_prefix("@@ "))
            && let Some(lines) = new_side(header)
        {
            hunks.entry(path.clone()).or_default().push(lines);
        }
    }
    hunks
}

/// `-a,b +c,d @@ ...` -> lines `c..c+d-1`; `d` is 1 when left out.
fn new_side(header: &str) -> Option<Lines> {
    let added = header.split(' ').find_map(|part| part.strip_prefix('+'))?;
    let (start, count) = match added.split_once(',') {
        Some((start, count)) => (start.parse().ok()?, count.parse().ok()?),
        None => (added.parse().ok()?, 1usize),
    };
    (count > 0).then(|| Lines {
        start,
        end: start + count - 1,
    })
}
