//! A read of a source file the guard can judge: one map_file outlines, in
//! a repository, small enough to outline, with how many lines it has and
//! how many the read takes.

use super::MOST_OF_A_FILE_PERCENT;
use super::reads::FileRead;
use crate::outline::Outliners;
use crate::outlines::{self, MAX_PARSE_BYTES, count_lines};
use crate::process;
use crate::regular_file::read_regular;
use crate::repo::git::HOOK_LIMIT;
use crate::repo::git::records;
use crate::roots::Reach;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct SourceRead {
    /// From its repository's top level.
    pub relative: String,
    pub file: PathBuf,
    pub lines: usize,
    /// The lines the read takes.
    pub taken: usize,
    /// The lines of the range, when the read names one.
    pub range: Option<(usize, usize)>,
}

impl SourceRead {
    /// `read`, when it reads a file `outliners` outline inside a
    /// repository; `None` for any other.
    pub fn of(outliners: &Outliners, read: &FileRead) -> Option<SourceRead> {
        outliners.for_path(read.path.to_str()?)?;
        let file = std::fs::canonicalize(&read.path).ok()?;
        let bytes = bytes_of(&file)?;
        let root = repository_of(&file)?;
        let lines = count_lines(&bytes);
        Some(SourceRead {
            relative: file.strip_prefix(root).ok()?.to_str()?.to_owned(),
            taken: read.taken(lines),
            range: read.is_ranged().then(|| (read.first, read.last(lines))),
            file,
            lines,
        })
    }

    /// Whether its repository is within `reach`: one beyond it is never
    /// answered about, since a refusal is given before the user is asked.
    pub fn within(&self, reach: &Reach) -> bool {
        repository_of(&self.file).is_some_and(|root| reach.holds(root))
    }

    /// The file's bytes as they are now; `None` when it is no longer a
    /// regular file small enough to outline.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        bytes_of(&self.file)
    }

    /// Whether the file does not parse cleanly as `outliners` read it now:
    /// its outline stops at the error, so it is no way into the file.
    pub fn has_parse_errors(&self, outliners: &Outliners) -> bool {
        self.bytes()
            .is_some_and(|bytes| outlines::parse(outliners, &self.relative, &bytes).parse_errors)
    }

    /// Whether it takes most of the file: what it leaves unread is too
    /// little for the outline to pay for itself.
    pub fn takes_most(&self) -> bool {
        self.taken * 100 >= self.lines * MOST_OF_A_FILE_PERCENT
    }
}

fn bytes_of(file: &Path) -> Option<Vec<u8>> {
    read_regular(file, MAX_PARSE_BYTES as u64)
}

/// The top level of the repository `file` is in: the nearest folder above
/// it with a `.git`.
pub fn repository_of(file: &Path) -> Option<&Path> {
    file.ancestors().find(|dir| dir.join(".git").exists())
}

/// The files of `files` git ignores, which map_file refuses, so the
/// outline is no way in. One `git check-ignore` for each repository among
/// them, the paths given on its input; a file outside any repository, or a
/// git that fails, is none ignored.
pub fn ignored_by_git<'a>(files: impl IntoIterator<Item = &'a Path>) -> BTreeSet<PathBuf> {
    let mut by_root: BTreeMap<&Path, BTreeSet<&str>> = BTreeMap::new();
    for file in files {
        let Some(root) = repository_of(file) else {
            continue;
        };
        if let Some(relative) = file.strip_prefix(root).ok().and_then(Path::to_str) {
            by_root.entry(root).or_default().insert(relative);
        }
    }
    by_root
        .iter()
        .flat_map(|(root, relatives)| {
            check_ignore(root, relatives)
                .into_iter()
                .map(|relative| root.join(relative))
        })
        .collect()
}

/// Of `relatives`, paths from the top level `root`, those git ignores.
fn check_ignore(root: &Path, relatives: &BTreeSet<&str>) -> Vec<String> {
    let Ok(mut git) = crate::repo::git::command(root) else {
        return Vec::new();
    };
    git.args(["check-ignore", "--stdin", "-z"]);
    let input: Vec<u8> = relatives
        .iter()
        .flat_map(|relative| relative.bytes().chain([0]))
        .collect();
    // Exit status 1 is none ignored, which is also what no answer is.
    process::output_fed(git, input, HOOK_LIMIT)
        .map(|out| records(out.as_bytes()).map(str::to_owned).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regular_file::tests::{fifo, within_bound};

    fn read_of(file: &Path) -> FileRead {
        FileRead {
            path: file.to_path_buf(),
            first: 1,
            count: None,
        }
    }

    #[test]
    fn a_fifo_with_a_source_name_is_no_source_read() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        let pipe = fifo(dir.path(), "pipe.ts");
        let read = within_bound(move || SourceRead::of(&Outliners::standard(), &read_of(&pipe)));
        assert!(read.is_none());
    }

    #[test]
    fn a_file_turned_into_a_fifo_after_the_look_gives_no_bytes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        let file = dir.path().join("a.ts");
        std::fs::write(&file, "export const a = 1;\n").unwrap();
        let read = SourceRead::of(&Outliners::standard(), &read_of(&file)).unwrap();
        assert_eq!(read.bytes().unwrap(), b"export const a = 1;\n");
        std::fs::remove_file(&file).unwrap();
        fifo(dir.path(), "a.ts");
        assert!(within_bound(move || read.bytes()).is_none());
    }
}
