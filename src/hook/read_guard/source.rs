//! A read of a source file the guard can judge: one map_file outlines, in
//! a repository, small enough to outline, with how many lines it has and
//! how many the read takes.

use super::MOST_OF_A_FILE_PERCENT;
use super::reads::FileRead;
use crate::outline::Outliners;
use crate::outlines::{MAX_PARSE_BYTES, count_lines};
use crate::regular_file::read_regular;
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
        let bytes = bytes_of(&file)?;
        let root = repository_of(&file)?;
        let lines = count_lines(&bytes);
        Some(SourceRead {
            relative: file.strip_prefix(root).ok()?.to_str()?.to_owned(),
            root: root.to_path_buf(),
            taken: read.taken(lines),
            range: read.is_ranged().then(|| (read.first, read.last(lines))),
            file,
            lines,
        })
    }

    /// The file's bytes as they are now; `None` when it is no longer a
    /// regular file small enough to outline.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        bytes_of(&self.file)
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

fn bytes_of(file: &Path) -> Option<Vec<u8>> {
    read_regular(file, MAX_PARSE_BYTES as u64)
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
