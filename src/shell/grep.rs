//! The grep of a Bash command that asks where one name is defined: the
//! first `grep`, `egrep`, `fgrep`, `rg`, `ag` or `git grep` whose one
//! pattern does, with the folder it ran in (after the `cd`s before it) and
//! the paths it was given. A pattern from a file, more than one pattern,
//! or a grep for the lines that do not match asks nothing of the kind.

use super::pattern::{Wanted, wanted};
use crate::shell::{self, GREPS, Segment};
use std::path::{Path, PathBuf};

/// A grep for a definition.
#[derive(Debug, PartialEq, Eq)]
pub struct Search {
    pub wanted: Wanted,
    /// Where it ran, from the command's own folder.
    pub dir: PathBuf,
    /// The paths it searched, as written.
    pub paths: Vec<String>,
}

const GIT: &str = "git";
const GIT_GREP: &str = "grep";
/// The short options of each program that take a value, the pattern's own
/// (`-e`) included.
const VALUED_GREP: &str = "ABCDdefmX";
const VALUED_RG: &str = "ABCEefgjMmrTt";
const VALUED_AG: &str = "ABCGgm";
const VALUED_GIT_GREP: &str = "ABCefmO";
/// The long options that take a value as the next word.
const VALUED_LONG: &[&str] = &[
    "--after-context",
    "--before-context",
    "--context",
    "--color",
    "--colour",
    "--encoding",
    "--exclude",
    "--exclude-dir",
    "--file",
    "--glob",
    "--iglob",
    "--include",
    "--max-count",
    "--max-depth",
    "--regexp",
    "--replace",
    "--sort",
    "--threads",
    "--type",
    "--type-not",
];
/// The option that gives a pattern.
const PATTERN: char = 'e';
const PATTERN_LONG: &str = "--regexp";
/// Options after which the pattern is not the one asked of the files: from
/// a file, or the lines that do not match it.
const NOT_ASKED: &[char] = &['f', 'v'];
const NOT_ASKED_LONG: &[&str] = &["--file", "--invert-match"];

/// The first grep of `command` that asks where a name is defined.
pub fn search(command: &str, home: Option<&Path>) -> Option<Search> {
    let segments = shell::segments(command);
    shell::located(&segments, home)
        .into_iter()
        .find_map(|(at, dir)| grep_of(&segments[at], dir))
}

fn grep_of(segment: &Segment, dir: PathBuf) -> Option<Search> {
    let (pattern, paths) = query(segment)?;
    Some(Search {
        wanted: wanted(&pattern)?,
        dir,
        paths,
    })
}

pub(crate) fn query(segment: &Segment) -> Option<(String, Vec<String>)> {
    let words = shell::words(&segment.text);
    let (valued, args) = match shell::command(&words) {
        [program, args @ ..] if GREPS.contains(&shell::program(program)) => {
            (valued_of(shell::program(program)), args)
        }
        [git, grep, args @ ..] if shell::program(git) == GIT && grep == GIT_GREP => {
            (VALUED_GIT_GREP, args)
        }
        _ => return None,
    };
    let (patterns, mut positional) = split(args, valued)?;
    let pattern = match patterns.as_slice() {
        [] if !positional.is_empty() => positional.remove(0),
        [one] => one.clone(),
        _ => return None,
    };
    Some((pattern, positional))
}

fn valued_of(program: &str) -> &'static str {
    match program {
        "rg" => VALUED_RG,
        "ag" => VALUED_AG,
        _ => VALUED_GREP,
    }
}

/// The patterns `-e` gave and the other words that are no option, or
/// `None` for options that ask another question.
fn split(args: &[String], valued: &str) -> Option<(Vec<String>, Vec<String>)> {
    let mut patterns = Vec::new();
    let mut positional = Vec::new();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        if let Some(long) = word.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((name, value)) => (format!("--{name}"), Some(value.to_owned())),
                None => (word.clone(), None),
            };
            if NOT_ASKED_LONG.contains(&name.as_str()) {
                return None;
            }
            let value = match value {
                Some(value) => Some(value),
                None if VALUED_LONG.contains(&name.as_str()) => Some(words.next()?.clone()),
                None => None,
            };
            if name == PATTERN_LONG {
                patterns.push(value?);
            }
            continue;
        }
        let Some(letters) = word.strip_prefix('-').filter(|letters| !letters.is_empty()) else {
            positional.push(word.clone());
            continue;
        };
        for (at, letter) in letters.char_indices() {
            if NOT_ASKED.contains(&letter) {
                return None;
            }
            if !valued.contains(letter) {
                continue;
            }
            let rest = &letters[at + letter.len_utf8()..];
            let value = match rest.is_empty() {
                true => words.next()?.clone(),
                false => rest.to_owned(),
            };
            if letter == PATTERN {
                patterns.push(value);
            }
            break;
        }
    }
    Some((patterns, positional))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(command: &str) -> Option<(String, String, Vec<String>)> {
        search(command, Some(Path::new("/home/me"))).map(|search| {
            (
                search.wanted.name,
                search.dir.display().to_string(),
                search.paths,
            )
        })
    }

    fn name(command: &str) -> Option<String> {
        asked(command).map(|(name, _, _)| name)
    }

    #[test]
    fn each_program_s_pattern_is_read() {
        for command in [
            "grep -rn 'fn total' src",
            "grep -rnE 'fn\\s+total\\b' src",
            "egrep -n \"fn total\" a.rs",
            "rg 'fn total'",
            "rg -n -t rust 'fn total' src",
            "rg -g '*.rs' -C 3 'fn total' src",
            "ag 'fn total' src",
            "git grep -n 'fn total'",
            "grep -rn -e 'fn total' src",
            "grep -rn --regexp='fn total' src",
            "grep -rn --include '*.rs' 'fn total' src",
            "grep -A3 'fn total' a.rs",
            "LC_ALL=C grep -rn 'fn total' src | head -5",
            "time rg 'fn total' -- src",
        ] {
            assert_eq!(name(command).as_deref(), Some("total"), "{command}");
        }
    }

    #[test]
    fn the_folder_and_the_paths_are_kept() {
        assert_eq!(
            asked("cd api && grep -rn 'class Cart' src lib"),
            Some((
                "Cart".into(),
                "api".into(),
                vec!["src".into(), "lib".into()]
            ))
        );
        assert_eq!(
            asked("ls; cd ~/shop && rg 'class Cart'").map(|(_, dir, _)| dir),
            Some("/home/me/shop".into())
        );
    }

    #[test]
    fn another_question_or_another_command_is_none() {
        for command in [
            "grep -rn total src",
            "grep -rnv 'fn total' src",
            "grep -rn --invert-match 'fn total' src",
            "grep -rn -f patterns.txt src",
            "grep -rn -e 'fn total' -e 'fn sum' src",
            "rg -t 'fn total' src",
            "git log --grep 'fn total'",
            "cat a.rs",
            "echo 'fn total'",
            "grep",
        ] {
            assert_eq!(name(command), None, "{command}");
        }
    }

    #[test]
    fn the_first_grep_asking_for_a_definition_is_the_one() {
        assert_eq!(
            name("grep -rn TODO src; grep -rn 'struct Cart' src").as_deref(),
            Some("Cart")
        );
    }
}
