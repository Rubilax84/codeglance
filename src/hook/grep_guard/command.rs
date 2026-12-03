//! The search a Bash command runs, when it is one the guard can read: some
//! plain `cd`s, then one grep (`grep`, `egrep`, `fgrep`, `rg`, `ag` or
//! `git grep`) that only pipes go on from, with one pattern. Anything else - a second command, a redirection, an expansion, a
//! pattern from a file, an inverted match - is not read.

use crate::shell::{self, GREPS, Segment};
use std::path::PathBuf;

/// Thrown away so often after a grep that it should not stop the reading.
const STDERR_TO_NULL: &str = "2>/dev/null";
const CD: &str = "cd";
const GIT: &str = "git";
const GIT_GREP: &str = "grep";
const END_OF_OPTIONS: &str = "--";
/// The options that give the pattern, and the ones that take it from a file.
const PATTERN_OPTIONS: &[&str] = &["-e", "--regexp"];
const PATTERN_FILE_OPTIONS: &[&str] = &["-f", "--file"];
const INVERT_OPTION: &str = "--invert-match";
const INVERT_LETTER: char = 'v';
/// Long options of grep, ripgrep and ag whose value may be the next word.
const LONG_WITH_VALUE: &[&str] = &[
    "--regexp",
    "--file",
    "--glob",
    "--iglob",
    "--type",
    "--type-not",
    "--max-count",
    "--after-context",
    "--before-context",
    "--context",
    "--max-depth",
    "--replace",
    "--include",
    "--exclude",
    "--exclude-dir",
    "--max-filesize",
    "--encoding",
    "--file-search-regex",
];

/// What the command searches for and where, each path relative to its
/// working directory (the `cd`s it ran first included); without a path
/// given, that directory.
#[derive(Debug, PartialEq, Eq)]
pub struct Search {
    pub pattern: String,
    pub paths: Vec<PathBuf>,
}

/// The program, for the short options that take a value: the same letter
/// means another thing in grep and in ripgrep (`-r`, `-E`); `git grep`
/// takes grep's.
#[derive(Clone, Copy)]
enum Program {
    Grep,
    Ripgrep,
    Ag,
}

impl Program {
    fn of(program: &str) -> Program {
        match program {
            "rg" => Program::Ripgrep,
            "ag" => Program::Ag,
            _ => Program::Grep,
        }
    }

    fn letters_with_value(self) -> &'static str {
        match self {
            Program::Grep => "efABCmdD",
            Program::Ripgrep => "efABCmgtTMjrE",
            Program::Ag => "ABCmGg",
        }
    }
}

pub fn search(command: &str) -> Option<Search> {
    let segments: Vec<Segment> = shell::segments(command)
        .into_iter()
        .filter(|segment| !segment.text.trim().is_empty())
        .collect();
    let at = segments.iter().position(|segment| !is_cd(segment))?;
    let mut dir = PathBuf::new();
    for segment in &segments[..at] {
        match shell::words(&segment.text).as_slice() {
            [_, to] if !segment.piped && shell::is_plain(&segment.text) && to != "-" => {
                dir.push(to)
            }
            _ => return None,
        }
    }
    let grep = &segments[at];
    if grep.piped || !segments[at + 1..].iter().all(|segment| segment.piped) {
        return None;
    }
    let text = grep.text.replace(STDERR_TO_NULL, " ");
    if !shell::is_plain(&text) {
        return None;
    }
    let words = shell::words(&text);
    let (kind, args) = match shell::command(&words) {
        [git, sub, args @ ..] if shell::program(git) == GIT && sub == GIT_GREP => {
            (Program::Grep, args)
        }
        [program, args @ ..] if GREPS.contains(&shell::program(program)) => {
            (Program::of(shell::program(program)), args)
        }
        _ => return None,
    };
    let (pattern, paths) = arguments(kind, args)?;
    let paths = match paths.is_empty() {
        true => vec![dir],
        false => paths.iter().map(|path| dir.join(path)).collect(),
    };
    Some(Search { pattern, paths })
}

fn is_cd(segment: &Segment) -> bool {
    shell::words(&segment.text)
        .first()
        .is_some_and(|word| word == CD)
}

/// The one pattern and the paths of a grep's arguments; `None` for several
/// patterns, a pattern file or an inverted match.
fn arguments(kind: Program, args: &[String]) -> Option<(String, Vec<String>)> {
    let mut patterns = Vec::new();
    let mut positional = Vec::new();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        if word == END_OF_OPTIONS {
            positional.extend(words.by_ref().cloned());
            break;
        }
        if let Some(long) = word.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((name, value)) => (format!("--{name}"), Some(value.to_owned())),
                None => (word.clone(), None),
            };
            if name == INVERT_OPTION || PATTERN_FILE_OPTIONS.contains(&name.as_str()) {
                return None;
            }
            let value = match (value, LONG_WITH_VALUE.contains(&name.as_str())) {
                (Some(value), _) => Some(value),
                (None, true) => Some(words.next()?.clone()),
                (None, false) => None,
            };
            if PATTERN_OPTIONS.contains(&name.as_str()) {
                patterns.push(value?);
            }
            continue;
        }
        let Some(letters) = word.strip_prefix('-').filter(|l| !l.is_empty()) else {
            positional.push(word.clone());
            continue;
        };
        for (at, letter) in letters.char_indices() {
            if letter == INVERT_LETTER {
                return None;
            }
            if !kind.letters_with_value().contains(letter) {
                continue;
            }
            let attached = &letters[at + letter.len_utf8()..];
            let value = match attached.is_empty() {
                true => words.next()?.clone(),
                false => attached.to_owned(),
            };
            let option = format!("-{letter}");
            if PATTERN_FILE_OPTIONS.contains(&option.as_str()) {
                return None;
            }
            if PATTERN_OPTIONS.contains(&option.as_str()) {
                patterns.push(value);
            }
            break;
        }
    }
    let pattern = match patterns.len() {
        0 if !positional.is_empty() => positional.remove(0),
        1 => patterns.remove(0),
        _ => return None,
    };
    Some((pattern, positional))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(command: &str) -> Option<(String, String)> {
        search(command).map(|s| {
            let paths: Vec<String> = s
                .paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            (s.pattern, paths.join(" "))
        })
    }

    fn found(pattern: &str, path: &str) -> Option<(String, String)> {
        Some((pattern.to_owned(), path.to_owned()))
    }

    #[test]
    fn each_grep_gives_its_pattern_and_its_path() {
        let cases = [
            (r#"grep -rn "class Cart" src"#, found("class Cart", "src")),
            ("rg 'fn total'", found("fn total", "")),
            ("egrep -r 'class Cart' .", found("class Cart", ".")),
            ("ag 'class Cart' lib", found("class Cart", "lib")),
            (
                "git grep -n 'class Cart' -- apps",
                found("class Cart", "apps"),
            ),
            (
                "/usr/bin/grep -e 'class Cart' -r src",
                found("class Cart", "src"),
            ),
            ("grep --regexp='class Cart' src", found("class Cart", "src")),
            ("grep --regexp 'class Cart' src", found("class Cart", "src")),
            ("rg -eclass src", found("class", "src")),
            (
                "LC_ALL=C time grep -rn 'class Cart'",
                found("class Cart", ""),
            ),
        ];
        for (command, want) in cases {
            assert_eq!(read(command), want, "{command}");
        }
    }

    #[test]
    fn an_option_s_value_is_not_the_pattern_whichever_way_it_is_given() {
        let cases = [
            ("grep -A 3 -rn 'class Cart' src", found("class Cart", "src")),
            ("grep -rnA3 'class Cart' src", found("class Cart", "src")),
            ("grep -rnA 3 'class Cart' src", found("class Cart", "src")),
            ("rg -g '*.ts' 'class Cart' src", found("class Cart", "src")),
            ("rg --type ts 'class Cart'", found("class Cart", "")),
            ("rg --type=ts 'class Cart'", found("class Cart", "")),
            (
                "grep --include '*.ts' -r 'class Cart' .",
                found("class Cart", "."),
            ),
            (
                "grep -rn --color 'class Cart' src",
                found("class Cart", "src"),
            ),
            ("grep -r 'class Cart' src", found("class Cart", "src")),
            ("rg -r x 'class Cart' src", found("class Cart", "src")),
            ("grep -E 'class Cart' src", found("class Cart", "src")),
            ("grep -- -class src", found("-class", "src")),
            (
                "grep -rn 'class Cart' apps libs",
                found("class Cart", "apps libs"),
            ),
            ("ag -G 'ts$' 'class Cart' lib", found("class Cart", "lib")),
            ("grep -m 1 -r 'class Cart' lib", found("class Cart", "lib")),
            ("git grep -A 2 'class Cart'", found("class Cart", "")),
        ];
        for (command, want) in cases {
            assert_eq!(read(command), want, "{command}");
        }
    }

    #[test]
    fn plain_cds_lead_to_the_path_and_pipes_may_follow() {
        assert_eq!(
            read("cd apps && rg 'class Cart'"),
            found("class Cart", "apps")
        );
        assert_eq!(
            read("cd apps && cd shop && grep -rn 'class Cart' src | head -5 | sort"),
            found("class Cart", "apps/shop/src")
        );
        assert_eq!(
            read("grep -rn 'class Cart' src 2>/dev/null | head"),
            found("class Cart", "src")
        );
        assert_eq!(
            read("grep -rn 'class Cart' src\n"),
            found("class Cart", "src")
        );
    }

    #[test]
    fn what_it_cannot_read_is_left_alone() {
        for command in [
            "ls",
            "",
            "grep",
            "grep -rn",
            "grep -A",
            "rg --glob",
            "cat x | grep 'class Cart'",
            "grep 'class Cart' src && ls",
            "grep 'class Cart' src; ls",
            "grep 'class Cart' src > out",
            "grep \"$NAME\" src",
            "grep -f patterns src",
            "grep --file=patterns src",
            "grep -rv 'class Cart' src",
            "grep --invert-match 'class Cart' src",
            "grep -e 'class Cart' -e 'class Basket' src",
            "cd - && grep 'class Cart'",
            "cd a b && grep 'class Cart'",
            "cd $HOME && grep 'class Cart'",
            "ls | cd a && grep 'class Cart'",
            "cd a | cd b && grep 'class Cart'",
            "cd a | grep 'class Cart'",
            "git log -S 'class Cart'",
            "echo grep 'class Cart'",
        ] {
            assert_eq!(read(command), None, "{command}");
        }
    }
}
