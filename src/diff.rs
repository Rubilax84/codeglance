//! What a change touched since a git ref: the lines each file gained, as
//! `git diff -U0` reports them (a file moved against its old path), and the
//! untracked files, whole. A path whose
//! name no answer could show as it is (a newline in it) is left out, as the
//! scan of the repository leaves it out.

use crate::repo::neutral_git::DIFF_OPTIONS;
use crate::repo::quoted::unquoted;
use crate::repo::{Repo, git};
use crate::shown::{echoed, is_plain};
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

/// Leaves a path out of a diff, taken as it is written, no glob.
const EXCLUDED: &str = ":(exclude,literal)";

/// The lines every file of `repo` gained between `reference` and the
/// working tree, untracked files included. The ref is resolved to a commit
/// first, so nothing a caller typed reaches `git diff` as an option. A
/// changed file that cannot be opened is left out, or git would fail the
/// whole diff on it.
pub fn since(repo: &Repo, reference: &str) -> Result<Hunks> {
    let root = repo.root();
    let commit = resolve(root, reference)?;
    let unopenable: Vec<String> = crate::repo::unopenable(repo)
        .into_iter()
        .map(|path| format!("{EXCLUDED}{path}"))
        .collect();
    let mut args = vec!["-c", "core.quotePath=false", "diff"];
    args.extend(DIFF_OPTIONS);
    args.extend([
        "-U0",
        "--no-color",
        // A file moved is compared with its old path: what was only moved
        // is no change, whatever `diff.renames` says.
        "--find-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        &commit,
        "--",
    ]);
    args.extend(unopenable.iter().map(String::as_str));
    let out = git::run(root, &args)?;
    let mut hunks = parse(&String::from_utf8_lossy(&out));
    let untracked = git::run(root, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    hunks.extend(untracked_whole(&untracked));
    Ok(hunks)
}

/// The files `git ls-files -z --others` listed, each new whole.
pub fn untracked_whole(listed: &[u8]) -> Hunks {
    git::records(listed)
        .filter(|path| is_plain(path))
        .map(|path| (path.to_owned(), vec![Lines::WHOLE]))
        .collect()
}

/// A ref starting with `-` would be read as an option, so it is refused
/// before git sees it.
pub fn resolve(root: &Path, reference: &str) -> Result<String> {
    let reference = reference.trim();
    if reference.is_empty() || reference.starts_with('-') {
        bail!(
            "`{}` is not a git ref: give a branch, tag or commit such as origin/dev",
            echoed(reference)
        );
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
    .with_context(|| format!("`{}` is not a commit in this repository", echoed(reference)))?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

/// The new-side ranges of a unified diff, by the `+++ b/<path>` before
/// them (git ends a name holding a space with a tab); a deletion (`+c,0`)
/// gains no line and a deleted file (`+++ /dev/null`) has no path.
pub fn parse(diff: &str) -> Hunks {
    read(diff, new_side, false)
}

/// The lines of the new side a unified diff touches, for a change that
/// must not pass through someone's code unseen: a deletion (`+c,0`)
/// touches the lines on both sides of where it was, and a deleted file
/// (`+++ /dev/null`) is touched whole, under its old path.
pub fn touched(diff: &str) -> Hunks {
    read(diff, touched_side, true)
}

fn read(diff: &str, side: fn(&str) -> Option<Lines>, deleted_whole: bool) -> Hunks {
    let mut hunks = Hunks::new();
    let mut old: Option<String> = None;
    let mut current: Option<String> = None;
    // The lines the hunk being read has still to show: inside it, a line
    // is content by its first character alone (`+++ x` is an added `++ x`).
    let mut left = Left::default();
    for line in diff.lines() {
        if left.more() && left.take(line) {
            continue;
        }
        if let Some(source) = line.strip_prefix("--- ") {
            old = header_path(source, "a/");
        } else if let Some(target) = line.strip_prefix("+++ ") {
            current = header_path(target, "b/");
            if deleted_whole
                && current.is_none()
                && let Some(old) = old.take()
            {
                hunks.insert(old, vec![Lines::WHOLE]);
            }
        } else if let Some(header) = line.strip_prefix("@@ ") {
            left = Left::of(header);
            if let (Some(path), Some(lines)) = (&current, side(header)) {
                hunks.entry(path.clone()).or_default().push(lines);
            }
        }
    }
    hunks
}

/// The path of a `---` or `+++` line, after `prefix`, unquoted when git
/// quoted it (a `"` or `\` in the name); `None` for `/dev/null` and for a
/// name no answer could show as it is.
fn header_path(raw: &str, prefix: &str) -> Option<String> {
    let raw = raw.trim_end_matches('\t');
    let raw = match raw.starts_with('"') {
        true => unquoted(raw)?,
        false => raw.to_owned(),
    };
    let path = raw.strip_prefix(prefix)?;
    is_plain(path).then(|| path.to_owned())
}

/// The old and new lines a hunk has still to show, from its header's
/// `-a,b +c,d` on.
#[derive(Default)]
struct Left {
    old: usize,
    new: usize,
}

impl Left {
    fn of(header: &str) -> Left {
        let count = |sign| range(header, sign).map_or(0, |(_, count)| count);
        Left {
            old: count('-'),
            new: count('+'),
        }
    }

    fn more(&self) -> bool {
        self.old > 0 || self.new > 0
    }

    /// `line` of the hunk counted: an added one, a removed one, a note
    /// (`\ No newline at end of file`) or one on both sides (an empty one
    /// too, its blank taken off). Any other is no line of a hunk: the hunk
    /// was cut short, nothing more of it is counted, and `false` says so.
    fn take(&mut self, line: &str) -> bool {
        match line.as_bytes().first() {
            Some(b'+') => self.new = self.new.saturating_sub(1),
            Some(b'-') => self.old = self.old.saturating_sub(1),
            Some(b'\\') => {}
            Some(b' ') | None => {
                self.old = self.old.saturating_sub(1);
                self.new = self.new.saturating_sub(1);
            }
            Some(_) => {
                *self = Left::default();
                return false;
            }
        }
        true
    }
}

/// `-a,b +c,d @@ ...` -> lines `c..c+d-1`; `d` is 1 when left out.
fn new_side(header: &str) -> Option<Lines> {
    let (start, count) = added(header)?;
    (count > 0).then(|| Lines {
        start,
        end: start + count - 1,
    })
}

/// `new_side`, and for a deletion after line `c` the lines `c` and `c+1`
/// around the place it was (line 1 for one at the top).
fn touched_side(header: &str) -> Option<Lines> {
    match added(header)? {
        (start, 0) => Some(Lines {
            start: start.max(1),
            end: start + 1,
        }),
        _ => new_side(header),
    }
}

/// `c` and `d` of `+c,d`.
fn added(header: &str) -> Option<(usize, usize)> {
    range(header, '+')
}

/// The start and count after `sign` in a hunk's header: `+c,d`, `-a,b`;
/// the count is 1 when left out.
fn range(header: &str, sign: char) -> Option<(usize, usize)> {
    let range = header.split(' ').find_map(|part| part.strip_prefix(sign))?;
    match range.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((range.parse().ok()?, 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
                        @@ -3,0 +4,2 @@\n+x\n+y\n@@ -9,2 +10,0 @@\n-p\n-q\n@@ -1 +0,0 @@\n-top\n\
                        diff --git a/gone.rs b/gone.rs\n--- a/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-z\n";

    #[test]
    fn content_inside_a_hunk_is_never_read_as_a_header() {
        let diff = "diff --git a/a.md b/a.md\n--- a/a.md\n+++ b/a.md\n\
                    @@ -1,3 +1,3 @@\n ctx\n \n--- old rule\n\\ No newline at end of file\n+++ new rule\n\
                    @@ -8 +8,2 @@\n-x\n+++ b/fake.rs\n+@@ -1 +1,9 @@\n\
                    diff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -2,0 +3 @@\n+y\n";
        assert_eq!(
            parse(diff),
            Hunks::from([
                (
                    "a.md".to_owned(),
                    vec![Lines { start: 1, end: 3 }, Lines { start: 8, end: 9 }]
                ),
                ("b.rs".to_owned(), vec![Lines { start: 3, end: 3 }]),
            ])
        );
    }

    #[test]
    fn a_hunk_cut_short_ends_at_the_next_header_and_an_empty_line_is_one_of_it() {
        let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
                    @@ -1,5 +1,5 @@\n-a\n+b\n@@ -9,2 +9,2 @@\n\n-x\n+++ b/fake.rs\n\
                    @@ -20 +20 @@\n-p\n+q\n\
                    diff --git a/c.rs b/c.rs\n--- a/c.rs\n+++ b/c.rs\n@@ -3 +3 @@\n-x\n+y\n";
        let lines = |start, end| Lines { start, end };
        assert_eq!(
            parse(diff),
            Hunks::from([
                (
                    "a.rs".to_owned(),
                    vec![lines(1, 5), lines(9, 10), lines(20, 20)]
                ),
                ("c.rs".to_owned(), vec![Lines { start: 3, end: 3 }]),
            ])
        );
    }

    #[test]
    fn the_lines_gained_leave_out_deletions_and_deleted_files() {
        assert_eq!(
            parse(DIFF),
            Hunks::from([("a.rs".to_owned(), vec![Lines { start: 4, end: 5 }])])
        );
    }

    #[test]
    fn the_lines_touched_hold_each_deletion_s_place_and_a_deleted_file_whole() {
        assert_eq!(
            touched(DIFF),
            Hunks::from([
                (
                    "a.rs".to_owned(),
                    vec![
                        Lines { start: 4, end: 5 },
                        Lines { start: 10, end: 11 },
                        Lines { start: 1, end: 1 },
                    ]
                ),
                ("gone.rs".to_owned(), vec![Lines::WHOLE]),
            ])
        );
    }
}
