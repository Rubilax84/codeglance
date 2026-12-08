//! A read of a source file the guard can judge: one map_file outlines, in
//! a repository, small enough to outline, with how many lines it has and
//! how many the read takes.

use super::MOST_OF_A_FILE_PERCENT;
use super::reads::FileRead;
use crate::outline::Outliners;
use crate::outlines::{MAX_PARSE_BYTES, count_lines};
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub struct SourceRead {
    /// From its repository's top level.
    pub relative: String,
    pub file: PathBuf,
    root: PathBuf,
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
        if std::fs::metadata(&file).ok()?.len() > MAX_PARSE_BYTES as u64 {
            return None;
        }
        let root = repository_of(&file)?;
        let lines = count_lines(&std::fs::read(&file).ok()?);
        Some(SourceRead {
            relative: file.strip_prefix(root).ok()?.to_str()?.to_owned(),
            root: root.to_path_buf(),
            taken: read.taken(lines),
            range: read.is_ranged().then(|| (read.first, read.last(lines))),
            file,
            lines,
        })
    }

    /// Whether it takes most of the file: what it leaves unread is too
    /// little for the outline to pay for itself.
    pub fn takes_most(&self) -> bool {
        self.taken * 100 >= self.lines * MOST_OF_A_FILE_PERCENT
    }

    /// Whether git ignores the file: map_file refuses it, so the outline
    /// is no way in. Asked only of a read about to be refused, since it
    /// starts git.
    pub fn ignored(&self) -> bool {
        git_ignores(&self.root, &self.relative)
    }
}

/// The top level of the repository `file` is in: the nearest folder above
/// it with a `.git`.
pub fn repository_of(file: &Path) -> Option<&Path> {
    file.ancestors().find(|dir| dir.join(".git").exists())
}

/// Whether git ignores `relative`, a path from the top level `root`.
pub fn git_ignores(root: &Path, relative: &str) -> bool {
    crate::repo::git::command(root)
        .args(["check-ignore", "-q", "--", relative])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
