//! The searches a Bash command runs that the guard can read: each pipeline
//! of it that is one grep (`grep`, `egrep`, `fgrep`, `rg`, `ag` or
//! `git grep`) with one pattern, over every file of its paths, printing the
//! lines it matches, with only `head`, `tail`, `sort` or `cat` after it -
//! under the directory the plain `cd`s before it moved to, whatever else
//! the command runs around it. A filter that names the files searched by
//! their name (grep's `--include`, ripgrep's `--glob` and `--type`) comes
//! with the search. A redirection, an expansion, a pattern from a file, an
//! inverted match, a match that ignores case (`-i`, ag's lowercase pattern),
//! another filter on the files, a count or a list of files, a pipe that
//! turns the lines into something else, a grep after a `cd` that cannot be
//! followed - none is read.

use super::files::Files;
use super::pattern::Dialect;
use super::program::Program;
use crate::shell::{self, GREPS, Segment};
use std::path::{Path, PathBuf};

/// What a pipe may go on to and still show the lines the grep found.
const SHOWING_PIPES: &[&str] = &["head", "tail", "sort", "cat"];
const GIT: &str = "git";
const GIT_GREP: &str = "grep";
const END_OF_OPTIONS: &str = "--";

/// The options that give the pattern, and the ones that take it from a file.
const PATTERN_OPTIONS: &[&str] = &["-e", "--regexp"];
const PATTERN_FILE_OPTIONS: &[&str] = &["-f", "--file"];
const INVERT_OPTION: &str = "--invert-match";
const INVERT_LETTER: char = 'v';
/// The option that matches only whole words: no longer name starts with
/// the one a pattern ends at.
const WORDS_OPTION: &str = "--word-regexp";
const WORDS_LETTER: char = 'w';
/// Long options that search only the files they name, which the search
/// keeps with it when the program is the one that takes them.
const NAMED_FILTERS: &[&str] = &["--include", "--glob", "--type"];
/// Long options that search only some of the files in another way: the
/// answer, from all of them, would not be what the grep shows.
const FILE_FILTERS: &[&str] = &[
    "--iglob",
    "--type-not",
    "--exclude",
    "--exclude-dir",
    "--max-depth",
    "--file-search-regex",
];
/// Long options that print something else than the lines matched: a count,
/// the files without a match, nothing.
const OTHER_OUTPUT: &[&str] = &[
    "--files-without-match",
    "--count",
    "--count-matches",
    "--quiet",
    "--silent",
    "--files",
];
/// The options that print lines around each match: a grep given one wants
/// the body of what it finds, not where it is.
const CONTEXT_OPTIONS: &[&str] = &["--after-context", "--before-context", "--context"];
const CONTEXT_LETTERS: &str = "ABC";
/// A context of no lines, which shows the match alone.
const NO_CONTEXT: &str = "0";
/// Long options of grep, ripgrep and ag whose value may be the next word.
const LONG_WITH_VALUE: &[&str] = &[
    "--regexp",
    "--file",
    "--max-count",
    "--after-context",
    "--before-context",
    "--context",
    "--replace",
    "--max-filesize",
    "--encoding",
    "--include",
    "--glob",
    "--type",
];

/// What the command searches for and where, each path relative to its
/// working directory (the `cd`s it ran first included); without a path
/// given, that directory.
#[derive(Debug, PartialEq, Eq)]
pub struct Search {
    /// One for each `-e`: a line matching any of them is matched.
    pub patterns: Vec<String>,
    /// How the program reads them.
    pub dialect: Dialect,
    pub paths: Vec<PathBuf>,
    /// The files of those paths it searches.
    pub files: Files,
    /// Whether the command is this search and its `cd`s only: anything else
    /// in it has to run again when the search is refused.
    pub alone: bool,
    /// Whether it asks for lines around each match (`-A`, `-B`, `-C`): the
    /// body of what it finds.
    pub context: bool,
    /// Whether it matches whole words only (`-w`).
    pub whole_words: bool,
    /// Whether it searches the files git ignores too, which the tools
    /// never read: `grep -r`, `rg --no-ignore`.
    pub ignored: bool,
}

/// Every search of `command` the guard can read, in order: each pipeline
/// that is one grep with only lines-showing pipes after it, whatever runs
/// before or after it, with the `cd`s before it followed (`~` from `home`).
pub fn searches(command: &str, home: Option<&Path>) -> Vec<Search> {
    let command = shell::without_error_redirections(command);
    let segments = shell::segments(&command);
    let located = shell::located(&segments, home);
    located
        .iter()
        .filter(|(at, _)| !segments[*at].piped)
        .filter_map(|(at, dir)| {
            let pipeline = *at..pipeline_end(&segments, *at);
            if !segments[at + 1..pipeline.end].iter().all(shows_lines) {
                return None;
            }
            let grep = grep(&segments[*at])?;
            let paths = match grep.paths.is_empty() {
                true => vec![dir.clone()],
                false => grep.paths.iter().map(|path| dir.join(path)).collect(),
            };
            let alone = located.iter().all(|(other, _)| {
                pipeline.contains(other) || segments[*other].text.trim().is_empty()
            });
            Some(Search {
                patterns: grep.patterns,
                dialect: grep.dialect,
                paths,
                files: grep.files,
                alone,
                context: grep.context,
                whole_words: grep.whole_words,
                ignored: grep.ignored,
            })
        })
        .collect()
}

/// Where the pipeline starting at `at` ends: the next segment no pipe feeds.
fn pipeline_end(segments: &[Segment], at: usize) -> usize {
    segments[at + 1..]
        .iter()
        .position(|segment| !segment.piped)
        .map_or(segments.len(), |after| at + 1 + after)
}

/// The patterns, their dialect, the paths and the files kept of a segment
/// that is a plain grep.
fn grep(segment: &Segment) -> Option<Arguments> {
    if !shell::is_plain(&segment.text) {
        return None;
    }
    let words = shell::words(&segment.text);
    let (kind, ignored, args) = match shell::command(&words) {
        [git, sub, args @ ..] if shell::program(git) == GIT && sub == GIT_GREP => {
            (Program::of(GIT_GREP), false, args)
        }
        [program, args @ ..] if GREPS.contains(&shell::program(program)) => {
            let kind = Program::of(shell::program(program));
            (kind, kind.0.searches_ignored(), args)
        }
        _ => return None,
    };
    arguments(kind, ignored, args)
}

/// Whether a segment after the grep is a pipe that still shows its lines.
fn shows_lines(segment: &Segment) -> bool {
    segment.piped
        && shell::command(&shell::words(&segment.text))
            .first()
            .is_some_and(|program| SHOWING_PIPES.contains(&shell::program(program)))
}

/// What the arguments of one grep say, its paths as written.
struct Arguments {
    patterns: Vec<String>,
    dialect: Dialect,
    paths: Vec<String>,
    files: Files,
    context: bool,
    whole_words: bool,
    ignored: bool,
}

/// The arguments of a grep, `ignored` when it searches the files git
/// ignores unless an option says otherwise; `None` for a pattern file, an inverted match, a
/// match that ignores case, a filter on the files it cannot keep or
/// another output than the lines matched.
fn arguments(
    (kind, mut dialect): (Program, Dialect),
    mut ignored: bool,
    args: &[String],
) -> Option<Arguments> {
    let mut patterns = Vec::new();
    let mut positional = Vec::new();
    let mut files = Files::default();
    let mut context = false;
    let mut case = kind.default_case();
    let mut whole_words = false;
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
            if name == INVERT_OPTION
                || PATTERN_FILE_OPTIONS.contains(&name.as_str())
                || FILE_FILTERS.contains(&name.as_str())
                || OTHER_OUTPUT.contains(&name.as_str())
                || (NAMED_FILTERS.contains(&name.as_str()) && kind.filter(&name).is_none())
            {
                return None;
            }
            let value = match (value, LONG_WITH_VALUE.contains(&name.as_str())) {
                (Some(value), _) => Some(value),
                (None, true) => Some(words.next()?.clone()),
                (None, false) => None,
            };
            dialect = kind.dialect(&name).unwrap_or(dialect);
            case = kind.case(&name).unwrap_or(case);
            whole_words |= name == WORDS_OPTION;
            ignored |= kind.unignores(&name);
            if CONTEXT_OPTIONS.contains(&name.as_str()) {
                context |= value.as_deref() != Some(NO_CONTEXT);
            }
            if PATTERN_OPTIONS.contains(&name.as_str()) {
                patterns.push(value?);
            } else if let Some(filter) = kind.filter(&name) {
                filter.keep(&mut files, &value?)?;
            }
            continue;
        }
        let Some(letters) = word.strip_prefix('-').filter(|l| !l.is_empty()) else {
            positional.push(word.clone());
            continue;
        };
        for (at, letter) in letters.char_indices() {
            if letter == INVERT_LETTER || kind.letters_not_answered().contains(letter) {
                return None;
            }
            let option = format!("-{letter}");
            dialect = kind.dialect(&option).unwrap_or(dialect);
            case = kind.case(&option).unwrap_or(case);
            whole_words |= letter == WORDS_LETTER;
            ignored |= kind.unignores(&option);
            if !kind.letters_with_value().contains(letter) {
                continue;
            }
            let attached = &letters[at + letter.len_utf8()..];
            let value = match attached.is_empty() {
                true => words.next()?.clone(),
                false => attached.to_owned(),
            };
            if CONTEXT_LETTERS.contains(letter) {
                context |= value != NO_CONTEXT;
            }
            if PATTERN_FILE_OPTIONS.contains(&option.as_str()) {
                return None;
            }
            if PATTERN_OPTIONS.contains(&option.as_str()) {
                patterns.push(value);
            } else if let Some(filter) = kind.filter(&option) {
                filter.keep(&mut files, &value)?;
            }
            break;
        }
    }
    if patterns.is_empty() && !positional.is_empty() {
        patterns.push(positional.remove(0));
    }
    if patterns.is_empty() || case.ignored_by(&patterns) {
        return None;
    }
    Some(Arguments {
        patterns,
        dialect,
        paths: positional,
        files,
        context,
        whole_words,
        ignored,
    })
}

#[cfg(test)]
#[path = "command_tests.rs"]
mod tests;
