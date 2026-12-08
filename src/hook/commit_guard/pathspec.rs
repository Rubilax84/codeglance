//! `--pathspec-from-file`: the paths a list in a file names, one a line,
//! or NUL-separated under `--pathspec-file-nul`, each from where git runs.
//! The list is read, never run; one on stdin or too long to read is not
//! known.

use crate::regular_file::read_regular;
use std::path::Path;

const FROM_FILE: &str = "--pathspec-from-file";
const FILE_NUL: &str = "--pathspec-file-nul";
const STDIN: &str = "-";
/// The longest list read: past it, what it names is not known.
const MAX_BYTES: u64 = 1 << 20;

/// The list one git command was given, if any.
#[derive(Default)]
pub struct List {
    file: Option<String>,
    nul: bool,
}

impl List {
    /// Whether `word` is about the list; its value, the next word of
    /// `rest` or after `=`, is taken with it.
    pub fn reads<T: AsRef<str>>(&mut self, word: &str, rest: &mut impl Iterator<Item = T>) -> bool {
        if word == FILE_NUL {
            self.nul = true;
        } else if word == FROM_FILE {
            let file = rest.next().map(|value| value.as_ref().to_owned());
            self.file = Some(file.unwrap_or_else(|| STDIN.to_owned()));
        } else if let Some(file) = word
            .strip_prefix(FROM_FILE)
            .and_then(|v| v.strip_prefix('='))
        {
            self.file = Some(file.to_owned());
        } else {
            return false;
        }
        true
    }

    /// The paths the list names as written, none without a list; `None`
    /// when it cannot be read.
    pub fn paths(&self, dir: &Path) -> Option<Vec<String>> {
        let Some(file) = &self.file else {
            return Some(Vec::new());
        };
        if file == STDIN {
            return None;
        }
        // A FIFO or a device blocks the open and never ends: not a list.
        let text = read_regular(&dir.join(file), MAX_BYTES)?;
        let text = String::from_utf8_lossy(&text);
        let separator = if self.nul { '\0' } else { '\n' };
        Some(
            text.split(separator)
                .map(|path| path.trim_end_matches('\r'))
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regular_file::tests::{fifo, within_bound};

    fn list(words: &[&str]) -> List {
        let mut list = List::default();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            assert!(list.reads(word, &mut words), "{word}");
        }
        list
    }

    #[test]
    fn a_list_names_its_paths_one_a_line_or_nul_separated() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("lines"), "a.ts\r\n\nsrc/b.ts\n").unwrap();
        std::fs::write(dir.path().join("nul"), "a b.ts\0c.ts\0").unwrap();
        let paths = |words: &[&str]| list(words).paths(dir.path());
        assert_eq!(
            paths(&["--pathspec-from-file", "lines"]).unwrap(),
            ["a.ts", "src/b.ts"]
        );
        assert_eq!(
            paths(&["--pathspec-file-nul", "--pathspec-from-file=nul"]).unwrap(),
            ["a b.ts", "c.ts"]
        );
        assert_eq!(List::default().paths(dir.path()), Some(Vec::new()));
    }

    #[test]
    fn a_list_that_is_not_a_regular_file_is_not_known_and_never_waits() {
        let dir = tempfile::tempdir().unwrap();
        fifo(dir.path(), "pipe");
        let root = dir.path().to_path_buf();
        let verdict = within_bound(move || {
            let known = |words: &[&str]| list(words).paths(&root);
            (
                known(&["--pathspec-from-file=pipe"]),
                known(&["--pathspec-from-file=/dev/stdin"]),
                known(&["--pathspec-from-file=."]),
            )
        });
        assert_eq!(verdict, (None, None, None));
    }

    #[test]
    fn a_list_on_stdin_missing_or_too_long_is_not_known() {
        let dir = tempfile::tempdir().unwrap();
        let long = "x\n".repeat(MAX_BYTES as usize / 2 + 1);
        std::fs::write(dir.path().join("long"), long).unwrap();
        for words in [
            &["--pathspec-from-file", "-"][..],
            &["--pathspec-from-file"],
            &["--pathspec-from-file=missing"],
            &["--pathspec-from-file", "long"],
        ] {
            assert_eq!(list(words).paths(dir.path()), None, "{words:?}");
        }
        assert!(!List::default().reads("--pathspec", &mut std::iter::empty::<&str>()));
    }
}
