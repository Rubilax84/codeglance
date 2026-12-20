//! Whether a grep at the start of a shell command looks through source: a
//! grep of a log, a file under a temporary folder or one file that is not
//! source (a README, a JSON) is not a lookup of code, however it is spelled.

use crate::outline::{extension, is_code_path};
use crate::shell::{self, Segment};

/// Short options that take a value, by program: the pattern and the paths
/// are what remains once these and their values are left out.
const VALUE_LETTERS: &[(&str, &str)] = &[("rg", "efmABCgtTjrEM"), ("ag", "ABCGgm")];
const GREP_VALUE_LETTERS: &str = "efmABCdD";
/// The options that give the pattern themselves; the first positional word
/// is then a path.
const PATTERN_LETTERS: &str = "ef";
const PATTERN_LONG: &[&str] = &["--regexp", "--file"];
/// Long options whose value is the next word.
const LONG_WITH_VALUE: &[&str] = &[
    "--regexp",
    "--file",
    "--max-count",
    "--after-context",
    "--before-context",
    "--context",
    "--include",
    "--exclude",
    "--exclude-dir",
    "--glob",
    "--type",
    "--type-not",
    "--replace",
    "--max-depth",
    "--threads",
    "--encoding",
    "--binary-files",
    "--devices",
    "--directories",
];
/// Folders a lookup of the repository's code is never made in.
const SCRATCH_DIRS: &[&str] = &[
    "/tmp/",
    "/private/tmp/",
    "/var/folders/",
    "/var/log/",
    "/private/var/",
    "$TMPDIR",
    ".agent-cache/",
];
/// What makes a word a pattern of files, not one file.
const GLOB_CHARACTERS: &[char] = &['*', '?', '{', '['];

/// Whether this grep searches source files or directories itself: one with
/// no path searches where it runs, and one with a path that may hold source.
pub fn searches_code(segment: &Segment) -> bool {
    let words = shell::words(&segment.text);
    let [program, args @ ..] = shell::command(&words) else {
        return false;
    };
    let paths = paths(shell::program(program), args);
    paths.is_empty() || paths.iter().any(|path| may_hold_source(path))
}

/// The paths a grep names, its pattern and its options left out.
fn paths(program: &str, args: &[String]) -> Vec<String> {
    let value_letters = VALUE_LETTERS
        .iter()
        .find(|(name, _)| *name == program)
        .map_or(GREP_VALUE_LETTERS, |(_, letters)| letters);
    let mut positional = Vec::new();
    let mut given = false;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        if word == "--" {
            positional.extend(words.by_ref().cloned());
        } else if let Some(long) = word.strip_prefix("--") {
            let name = long.split('=').next().unwrap_or(long);
            let name = format!("--{name}");
            given |= PATTERN_LONG.contains(&name.as_str());
            if !long.contains('=') && LONG_WITH_VALUE.contains(&name.as_str()) {
                words.next();
            }
        } else if let Some(letters) = word.strip_prefix('-').filter(|l| !l.is_empty()) {
            let taking = letters
                .char_indices()
                .find(|(_, letter)| value_letters.contains(*letter));
            if let Some((at, letter)) = taking {
                given |= PATTERN_LETTERS.contains(letter);
                if at + letter.len_utf8() == letters.len() {
                    words.next();
                }
            }
        } else {
            positional.push(word.clone());
        }
    }
    if !given && !positional.is_empty() {
        positional.remove(0);
    }
    positional
}

/// Whether a path may be, or hold, source: a folder or a file of code; not
/// a file of another kind, nor anything under a scratch folder.
pub(super) fn may_hold_source(path: &str) -> bool {
    if SCRATCH_DIRS.iter().any(|dir| path.contains(dir)) {
        return false;
    }
    let extension = extension(path);
    path.ends_with('/')
        || extension.is_empty()
        || path.contains(GLOB_CHARACTERS) && extension.contains(GLOB_CHARACTERS)
        || is_code_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::segments;

    fn counts(command: &str) -> bool {
        let segments = segments(command);
        searches_code(&segments[0])
    }

    #[test]
    fn a_grep_with_no_path_or_a_path_of_source_searches_code() {
        for command in [
            "grep -rn saveOrder src",
            "rg -l Cart",
            "grep -rn x .",
            "grep x a.ts b.log",
            "grep -rn x src/",
            "rg x apps libs",
            "rg -g '*.ts' x src",
            "rg -tts x",
            "grep -e x -e y lib.rs",
            "grep -rn x 'src/**/*.{ts,js}'",
            "grep -rn x ~/work/app",
            "grep -rn x -- src",
            "grep -A 3 x main.rs",
            "grep --include=*.rs -rn x crates",
            "rg --glob '*.ts' x web",
            "grep --regexp x src",
            "grep -m1 x Makefile",
        ] {
            assert!(counts(command), "{command}");
        }
    }

    #[test]
    fn a_grep_of_a_log_or_a_temporary_file_is_not_a_lookup_of_code() {
        for command in [
            "grep ERROR server.log",
            "grep -n FAILED /tmp/out",
            "grep -c x /private/tmp/claude/s/scratch/notes.rs",
            "rg x /var/folders/ab/T/out.txt",
            "grep x .agent-cache/logs/test.rs",
            "grep -rn x /tmp/work/src",
            "grep x $TMPDIR/out",
            "grep -e fail /var/log/system.log",
            "rg -g '*.ts' x /tmp/clone",
        ] {
            assert!(!counts(command), "{command}");
        }
    }

    #[test]
    fn a_grep_of_one_file_that_is_not_source_is_not_a_lookup_of_code() {
        for command in [
            "grep version package.json",
            "grep -n Added CHANGELOG.md",
            "rg x docs/guide.md",
            "grep -e a -e b data.jsonl",
            "grep -m 3 x notes.txt",
            "rg --glob '*.ts' x notes.txt",
            "grep x Cargo.toml Cargo.lock",
            "grep -E 'a|b' config.yaml",
        ] {
            assert!(!counts(command), "{command}");
        }
    }

    #[test]
    fn one_path_of_source_among_others_is_enough() {
        assert!(counts("grep x notes.txt src"));
        assert!(counts("grep x /tmp/a.log main.rs"));
        assert!(!counts("grep x notes.txt /tmp/a.log"));
    }
}
