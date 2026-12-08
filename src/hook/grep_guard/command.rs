//! The searches a Bash command runs that the guard can read: each pipeline
//! of it that is one grep (`grep`, `egrep`, `fgrep`, `rg`, `ag` or
//! `git grep`) with one pattern, over every file of its paths, printing the
//! lines it matches, with only `head`, `tail`, `sort` or `cat` after it -
//! under the directory the plain `cd`s before it moved to, whatever else
//! the command runs around it. A filter that names the files searched by
//! their name (grep's `--include`, ripgrep's `--glob` and `--type`) comes
//! with the search. A redirection, an expansion, a pattern from a file, an
//! inverted match, another filter on the files, a count or a list of files, a pipe that turns the lines into something else, a grep
//! after a `cd` that cannot be followed - none is read.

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
            let (patterns, dialect, paths, files) = grep(&segments[*at])?;
            let paths = match paths.is_empty() {
                true => vec![dir.clone()],
                false => paths.iter().map(|path| dir.join(path)).collect(),
            };
            let alone = located.iter().all(|(other, _)| {
                pipeline.contains(other) || segments[*other].text.trim().is_empty()
            });
            Some(Search {
                patterns,
                dialect,
                paths,
                files,
                alone,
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
    let (kind, args) = match shell::command(&words) {
        [git, sub, args @ ..] if shell::program(git) == GIT && sub == GIT_GREP => {
            (Program::of(GIT_GREP), args)
        }
        [program, args @ ..] if GREPS.contains(&shell::program(program)) => {
            (Program::of(shell::program(program)), args)
        }
        _ => return None,
    };
    arguments(kind, args)
}

/// Whether a segment after the grep is a pipe that still shows its lines.
fn shows_lines(segment: &Segment) -> bool {
    segment.piped
        && shell::command(&shell::words(&segment.text))
            .first()
            .is_some_and(|program| SHOWING_PIPES.contains(&shell::program(program)))
}

/// The patterns of a grep, their dialect, its paths and the files it keeps.
type Arguments = (Vec<String>, Dialect, Vec<String>, Files);

/// The arguments of a grep; `None` for a pattern file, an inverted match, a
/// filter on the files it cannot keep or another output than the lines
/// matched.
fn arguments((kind, mut dialect): (Program, Dialect), args: &[String]) -> Option<Arguments> {
    let mut patterns = Vec::new();
    let mut positional = Vec::new();
    let mut files = Files::default();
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
            dialect = kind.dialect(&format!("-{letter}")).unwrap_or(dialect);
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
            } else if let Some(filter) = kind.filter(&option) {
                filter.keep(&mut files, &value)?;
            }
            break;
        }
    }
    if patterns.is_empty() && !positional.is_empty() {
        patterns.push(positional.remove(0));
    }
    (!patterns.is_empty()).then_some((patterns, dialect, positional, files))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/home/me";

    /// The first search of `command`, its pattern and its paths.
    fn read(command: &str) -> Option<(String, String)> {
        searches(command, Some(Path::new(HOME)))
            .into_iter()
            .next()
            .map(|s| {
                let paths: Vec<String> = s
                    .paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                (s.patterns.join("|"), paths.join(" "))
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
            (
                "grep -rn -e 'fn a' -e 'fn b' src",
                found("fn a|fn b", "src"),
            ),
            (
                "rg --regexp 'fn a' -e 'fn b' src",
                found("fn a|fn b", "src"),
            ),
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
            (
                "grep -rn --color 'class Cart' src",
                found("class Cart", "src"),
            ),
            ("grep -r 'class Cart' src", found("class Cart", "src")),
            ("rg -r x 'class Cart' src", found("class Cart", "src")),
            ("rg -M 80 'class Cart' src", found("class Cart", "src")),
            ("rg -j 2 'class Cart' src", found("class Cart", "src")),
            (
                "rg --max-count 1 'class Cart' src",
                found("class Cart", "src"),
            ),
            ("grep -E 'class Cart' src", found("class Cart", "src")),
            ("grep -- -class src", found("-class", "src")),
            (
                "grep -rn 'class Cart' apps libs",
                found("class Cart", "apps libs"),
            ),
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
            read("grep -rn 'class Cart' src | tail -2 | cat"),
            found("class Cart", "src")
        );
        assert_eq!(
            read("rg -L 'class Cart' src | /usr/bin/sort"),
            found("class Cart", "src"),
            "ripgrep's -L follows links"
        );
        assert_eq!(
            read("grep -rn 'class Cart' src 2>&1 | head"),
            found("class Cart", "src")
        );
        assert_eq!(
            read("grep -rn 'class Cart' src\n"),
            found("class Cart", "src")
        );
    }

    /// The files the first search of `command` keeps, of `paths`.
    fn kept<'a>(command: &str, paths: &[&'a str]) -> Vec<&'a str> {
        let search = searches(command, None).into_iter().next().expect(command);
        paths
            .iter()
            .copied()
            .filter(|path| search.files.keeps(path))
            .collect()
    }

    #[test]
    fn a_filter_naming_the_files_comes_with_the_search() {
        let paths = ["a/cart.ts", "a/cart.tsx", "a/cart.spec.ts", "a/cart.py"];
        let cases: [(&str, &[&str]); 9] = [
            ("grep -rn 'class Cart' .", &paths),
            (
                "grep -rn --include='*.ts' 'class Cart' .",
                &["a/cart.ts", "a/cart.spec.ts"],
            ),
            (
                "grep -rn --include '*.spec.ts' 'class Cart' .",
                &["a/cart.spec.ts"],
            ),
            (
                "grep -r --include='*.ts' --include='*.py' 'class Cart' a",
                &["a/cart.ts", "a/cart.spec.ts", "a/cart.py"],
            ),
            ("rg -g '*.tsx' 'class Cart'", &["a/cart.tsx"]),
            (
                "rg --glob='*.{ts,tsx}' 'class Cart'",
                &["a/cart.ts", "a/cart.tsx", "a/cart.spec.ts"],
            ),
            ("rg -tpy 'class Cart'", &["a/cart.py"]),
            (
                "rg -n --type ts 'class Cart'",
                &["a/cart.ts", "a/cart.tsx", "a/cart.spec.ts"],
            ),
            ("rg --type=py -n 'class Cart' src", &["a/cart.py"]),
        ];
        for (command, want) in cases {
            assert_eq!(kept(command, &paths), want, "{command}");
        }
        assert_eq!(
            read("rg -t ts -g '*.ts' 'class Cart' src"),
            found("class Cart", "src"),
            "a filter's value is not the pattern nor a path"
        );
        assert_eq!(
            read("grep -rn --include '*.ts' 'class Cart' src"),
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
            "grep --context",
            "cat x | grep 'class Cart'",
            "grep 'class Cart' src > out",
            "grep \"$NAME\" src",
            "grep -f patterns src",
            "grep --file=patterns src",
            "grep -rv 'class Cart' src",
            "grep --invert-match 'class Cart' src",
            "cd - && grep 'class Cart'",
            "cd a b && grep 'class Cart'",
            "cd $HOME && grep 'class Cart'",
            "ls | cd a && grep 'class Cart'",
            "cd a | cd b && grep 'class Cart'",
            "cd a | grep 'class Cart'",
            "git log -S 'class Cart'",
            "rg -T ts 'class Cart'",
            "rg --type-not ts 'class Cart'",
            "rg --iglob '*.ts' 'class Cart'",
            "rg -g '!*.spec.ts' 'class Cart'",
            "rg -g 'src/*.ts' 'class Cart'",
            "rg --type cobol 'class Cart'",
            "rg --include '*.ts' 'class Cart'",
            "grep -r --glob '*.ts' 'class Cart' .",
            "grep -r --type ts 'class Cart' .",
            "grep -r --include='*.[jt]s' 'class Cart' .",
            "grep -r --exclude='*.spec.ts' 'class Cart' .",
            "grep -r --exclude-dir dist 'class Cart' .",
            "rg --max-depth 1 'class Cart'",
            "ag -G 'ts$' 'class Cart' lib",
            "ag -g cart",
            "ag --file-search-regex ts 'class Cart'",
            "grep -rL 'class Cart' src",
            "grep -rc 'class Cart' src",
            "grep -rq 'class Cart' src",
            "grep --files-without-match 'class Cart' src",
            "grep --count 'class Cart' src",
            "rg --count-matches 'class Cart'",
            "rg -c 'class Cart'",
            "rg -q 'class Cart'",
            "rg --quiet 'class Cart'",
            "ag --silent 'class Cart'",
            "rg --files 'class Cart'",
            "ag -L 'class Cart'",
            "ag -c 'class Cart'",
            "grep -rl 'class Cart' src | xargs wc -l",
            "grep -rn 'class Cart' src | grep spec",
            "grep -rn 'class Cart' src | wc -l",
            "grep -rn 'class Cart' src | head -3 | wc -l",
            "echo grep 'class Cart'",
        ] {
            assert_eq!(read(command), None, "{command}");
        }
    }

    #[test]
    fn a_grep_among_other_commands_is_read_with_the_cds_before_it() {
        let cases = [
            (
                "cd ~/work/shop && grep -n -A22 'export function total' src/a.ts; cat b.ts",
                found("export function total", "/home/me/work/shop/src/a.ts"),
            ),
            ("cd ~ && rg 'class Cart'", found("class Cart", "/home/me")),
            ("cd ~/ && rg 'class Cart'", found("class Cart", "/home/me")),
            (
                "cd /srv/shop && rg 'class Cart' src",
                found("class Cart", "/srv/shop/src"),
            ),
            (
                "sed -n 1,9p a.ts; cd apps && grep -rn 'class Cart' . | head -3; git diff",
                found("class Cart", "apps/."),
            ),
            (
                "grep -rn 'Cart' src | wc -l; grep -rn 'class Cart' lib",
                found("class Cart", "lib"),
            ),
            ("grep 'class Cart' src && ls", found("class Cart", "src")),
            ("ls || grep 'class Cart' src", found("class Cart", "src")),
            (
                "echo x | wc -l; grep 'class Cart' src",
                found("class Cart", "src"),
            ),
        ];
        for (command, want) in cases {
            assert_eq!(read(command), want, "{command}");
        }
        let all: Vec<String> = searches(
            "grep -rn 'Cart' src | wc -l; grep -rn 'class Cart' lib | head",
            None,
        )
        .into_iter()
        .map(|search| search.patterns.join("|"))
        .collect();
        assert_eq!(all, ["class Cart"], "a grep piped on to wc is not read");
    }

    #[test]
    fn each_program_reads_its_pattern_in_the_dialect_its_options_say() {
        let dialect = |command: &str| searches(command, None).first().map(|s| s.dialect);
        let cases = [
            ("grep -rn 'fn a' src", Dialect::Basic),
            ("grep -rnE 'fn a' src", Dialect::Extended),
            ("grep --extended-regexp 'fn a' src", Dialect::Extended),
            ("grep -P 'fn a' src", Dialect::Extended),
            ("grep -rF 'fn a' src", Dialect::Fixed),
            ("grep --fixed-strings 'fn a' src", Dialect::Fixed),
            ("grep -E -G 'fn a' src", Dialect::Basic),
            ("grep -F --basic-regexp 'fn a' src", Dialect::Basic),
            ("egrep 'fn a' src", Dialect::Extended),
            ("fgrep 'fn a' src", Dialect::Fixed),
            ("git grep -E 'fn a'", Dialect::Extended),
            ("git grep 'fn a'", Dialect::Basic),
            ("rg 'fn a' src", Dialect::Extended),
            ("rg -E utf8 'fn a' src", Dialect::Extended),
            ("rg -F 'fn a' src", Dialect::Fixed),
            ("rg --fixed-strings 'fn a' src", Dialect::Fixed),
            ("rg -P 'fn a' src", Dialect::Extended),
            ("ag 'fn a' src", Dialect::Extended),
            ("ag -Q 'fn a' src", Dialect::Fixed),
            ("ag --literal 'fn a' src", Dialect::Fixed),
        ];
        for (command, want) in cases {
            assert_eq!(dialect(command), Some(want), "{command}");
        }
        let patterns = |command: &str| searches(command, None).remove(0).patterns;
        assert_eq!(patterns("grep -e 'fn a' -e 'fn b' src"), ["fn a", "fn b"]);
        assert_eq!(
            patterns("rg --regexp='fn a' -e'fn b' src"),
            ["fn a", "fn b"]
        );
    }

    #[test]
    fn a_search_is_alone_only_beside_its_cds_and_its_pipes() {
        let alone = |command: &str| {
            searches(command, Some(Path::new(HOME)))
                .first()
                .map(|search| search.alone)
        };
        assert_eq!(alone("grep -rn 'class Cart' src"), Some(true));
        assert_eq!(
            alone("cd a && cd ~/b && grep -rn 'class Cart' src | head -3 | sort"),
            Some(true)
        );
        assert_eq!(alone("grep -rn 'class Cart' src\n"), Some(true));
        assert_eq!(alone("grep -rn 'class Cart' src; ls"), Some(false));
        assert_eq!(alone("ls && grep -rn 'class Cart' src"), Some(false));
        assert_eq!(alone("cat a | wc; grep -rn 'class Cart' src"), Some(false));
    }

    #[test]
    fn nothing_after_a_cd_it_cannot_follow_is_read() {
        for command in [
            "cd ~other && grep 'class Cart'",
            "cd ~/$DIR && grep 'class Cart'",
            "cd ~/a b && grep 'class Cart'",
            "cd ~ x && grep 'class Cart'",
            "cd && grep 'class Cart'",
            "grep -rn 'Cart' src; cd - && grep 'class Cart' src",
        ] {
            let patterns: Vec<String> = searches(command, Some(Path::new(HOME)))
                .into_iter()
                .map(|search| search.patterns.join("|"))
                .filter(|pattern| pattern.contains("class"))
                .collect();
            assert!(patterns.is_empty(), "{command}: {patterns:?}");
        }
        assert_eq!(
            read("(cd apps && grep -rn 'class Cart' .)"),
            None,
            "a cd in a subshell"
        );
    }

    #[test]
    fn a_grep_whose_lines_a_substitution_takes_is_not_read() {
        for command in [
            "f=$(grep -rl 'class Cart' src); echo $f",
            "diff <(grep -rn 'class Cart' a) <(grep -rn 'class Cart' b)",
            "tee >(grep 'class Cart') < notes",
            "echo $(ls; grep -rn 'class Cart' src)",
        ] {
            assert_eq!(read(command), None, "{command}");
        }
        assert_eq!(
            read("x=$(cd apps && pwd); grep -rn 'class Cart' src"),
            found("class Cart", "src"),
            "a cd inside a substitution moves nothing after it"
        );
        assert_eq!(
            read("(grep -rn 'class Cart' src)"),
            found("class Cart", "src"),
            "a subshell's lines are shown"
        );
        assert_eq!(
            searches("cd ~ && grep 'class Cart'", None),
            [],
            "no home to go to"
        );
    }
}
