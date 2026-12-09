//! The grep a search runs, for what its options mean: the same letter is
//! another thing in grep and in ripgrep (`-r`, `-E`, `-F`), and `git grep`
//! takes grep's. Each also reads its pattern in a dialect of its own: grep
//! a basic regular expression unless told otherwise, ripgrep and ag an
//! extended one, `fgrep`, `-F` and ag's `-Q` none at all. And each
//! matches letters of the other case its own way: grep and ripgrep tell
//! them apart unless told otherwise, ag only when the pattern holds a
//! capital (smart case).

use super::files::Files;
use super::pattern::Dialect;

#[derive(Clone, Copy)]
pub enum Program {
    Grep,
    Ripgrep,
    Ag,
}

impl Program {
    /// The program `name` runs, with the dialect it reads a pattern in
    /// before any option changes it.
    pub fn of(name: &str) -> (Program, Dialect) {
        match name {
            "rg" => (Program::Ripgrep, Dialect::Extended),
            "ag" => (Program::Ag, Dialect::Extended),
            "egrep" => (Program::Grep, Dialect::Extended),
            "fgrep" => (Program::Grep, Dialect::Fixed),
            _ => (Program::Grep, Dialect::Basic),
        }
    }

    pub fn letters_with_value(self) -> &'static str {
        match self {
            Program::Grep => "efABCmdD",
            Program::Ripgrep => "efABCmMjrEgt",
            Program::Ag => "ABCm",
        }
    }

    /// A filter on the files it does not keep (`-T`, ag's `-G`) or another
    /// output than the lines matched (`-L`, `-c`, `-q`).
    pub fn letters_not_answered(self) -> &'static str {
        match self {
            Program::Grep => "Lcq",
            Program::Ripgrep => "Tcq",
            Program::Ag => "GgLc",
        }
    }

    /// The dialect `option` (`-E`, `--fixed-strings`) switches the pattern
    /// to, when it switches it; of several, the last one given holds.
    pub fn dialect(self, option: &str) -> Option<Dialect> {
        match (self, option) {
            (Program::Grep, "-G" | "--basic-regexp") => Some(Dialect::Basic),
            (Program::Grep, "-E" | "--extended-regexp" | "-P" | "--perl-regexp") => {
                Some(Dialect::Extended)
            }
            (Program::Ripgrep | Program::Grep, "-F" | "--fixed-strings") => Some(Dialect::Fixed),
            (Program::Ag, "-Q" | "--literal" | "-F" | "--fixed-strings") => Some(Dialect::Fixed),
            _ => None,
        }
    }

    /// How it matches letters of the other case before any option says.
    pub fn default_case(self) -> Case {
        match self {
            Program::Ag => Case::Smart,
            Program::Grep | Program::Ripgrep => Case::Sensitive,
        }
    }

    /// The case `option` (`-i`, `--smart-case`) switches matching to, when
    /// it switches it; of several, the last one given holds. `-s` is
    /// grep's "no messages", ripgrep's and ag's "case sensitive".
    pub fn case(self, option: &str) -> Option<Case> {
        match (self, option) {
            (_, "-i" | "--ignore-case") | (Program::Grep, "-y") => Some(Case::Insensitive),
            (Program::Grep, "--no-ignore-case") => Some(Case::Sensitive),
            (Program::Ripgrep | Program::Ag, "-s" | "--case-sensitive") => Some(Case::Sensitive),
            (Program::Ripgrep | Program::Ag, "-S" | "--smart-case") => Some(Case::Smart),
            _ => None,
        }
    }

    /// Whether it searches the files git ignores before any option says:
    /// grep knows nothing of git; ripgrep and ag skip them, and so does
    /// `git grep`, read as grep but not this program.
    pub fn searches_ignored(self) -> bool {
        matches!(self, Program::Grep)
    }

    /// Whether `option` makes it search the files git ignores too (or the
    /// ones a link leads to, outside what git keeps).
    pub fn unignores(self, option: &str) -> bool {
        matches!(
            (self, option),
            (
                Program::Ripgrep,
                "-u" | "--unrestricted" | "--no-ignore" | "--no-ignore-vcs" | "-L" | "--follow"
            ) | (
                Program::Ag,
                "-u" | "-U" | "--unrestricted" | "--skip-vcs-ignores"
            ) | (Program::Grep, "--no-index" | "--no-exclude-standard")
        )
    }

    /// The filter `option` names the files by, when this program takes it.
    pub fn filter(self, option: &str) -> Option<Filter> {
        match (self, option) {
            (Program::Grep, "--include") => Some(Filter::Glob),
            (Program::Ripgrep, "--glob" | "-g") => Some(Filter::Glob),
            (Program::Ripgrep, "--type" | "-t") => Some(Filter::Type),
            _ => None,
        }
    }
}

/// How a filter names the files a search keeps.
#[derive(Clone, Copy)]
pub enum Filter {
    Glob,
    Type,
}

impl Filter {
    /// Keep the files `value` names; `None` for a value it cannot read.
    pub fn keep(self, files: &mut Files, value: &str) -> Option<()> {
        match self {
            Filter::Glob => files.include(value),
            Filter::Type => files.include_type(value),
        }
    }
}

/// How a search matches letters of the other case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Sensitive,
    Insensitive,
    /// Insensitive for a pattern without a capital, as written: a capital
    /// right after `\` is a class of characters (`\S`), not a letter.
    Smart,
}

impl Case {
    /// Whether one of `patterns` matches letters of the other case: an
    /// answer from the tools, which tell them apart, would miss those.
    pub fn ignored_by(self, patterns: &[String]) -> bool {
        match self {
            Case::Sensitive => false,
            Case::Insensitive => true,
            Case::Smart => patterns.iter().any(|pattern| !has_capital(pattern)),
        }
    }
}

/// Whether `pattern` holds a capital letter that is not an escape.
fn has_capital(pattern: &str) -> bool {
    let mut escaped = false;
    pattern.chars().any(|c| {
        let capital = !escaped && c.is_uppercase();
        escaped = !escaped && c == '\\';
        capital
    })
}
