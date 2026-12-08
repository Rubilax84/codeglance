//! `--pathspec-from-file`: the paths a list in a file names, one a line,
//! or NUL-separated under `--pathspec-file-nul`, each from where git runs.
//! The list is read, never run; one on stdin or too long to read is not
//! known.

use std::io::Read;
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
        let mut text = Vec::new();
        let path = dir.join(file);
        // A FIFO or a device blocks the open and never ends: not a list.
        if !std::fs::metadata(&path).ok()?.is_file() {
            return None;
        }
        let opened = std::fs::File::open(path).ok()?;
        opened.take(MAX_BYTES + 1).read_to_end(&mut text).ok()?;
        if text.len() as u64 > MAX_BYTES {
            return None;
        }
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
        let fifo = dir.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        assert!(made.unwrap().success());
        let (sender, receiver) = std::sync::mpsc::channel();
        let root = dir.path().to_path_buf();
        std::thread::spawn(move || {
            let known = |words: &[&str]| list(words).paths(&root);
            let _ = sender.send((
                known(&["--pathspec-from-file=pipe"]),
                known(&["--pathspec-from-file=/dev/stdin"]),
                known(&["--pathspec-from-file=."]),
            ));
        });
        let verdict = receiver.recv_timeout(std::time::Duration::from_secs(5));
        assert_eq!(verdict.expect("the open blocked"), (None, None, None));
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
