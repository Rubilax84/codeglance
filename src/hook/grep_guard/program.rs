//! The grep a search runs, for what its options mean: the same letter is
//! another thing in grep and in ripgrep (`-r`, `-E`, `-F`), and `git grep`
//! takes grep's. Each also reads its pattern in a dialect of its own: grep
//! a basic regular expression unless told otherwise, ripgrep and ag an
//! extended one, `fgrep`, `-F` and ag's `-Q` none at all.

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
