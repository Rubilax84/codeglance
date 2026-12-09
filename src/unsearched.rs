//! The code files a search through outlines could not look into: too
//! large to outline, or unreadable. A definition there is one the answer
//! does not hold, so the answer names them rather than say "no definition"
//! as if every file had been read. A file read up to a parse error is
//! named too when nothing was found: its outline stops there, and the name
//! asked for may be past it.

use crate::outline::{LARGE, UNREADABLE};
use crate::outlines::MAX_PARSE_BYTES;
use crate::shown::shown;

/// The most paths of one kind named; the rest are counted.
const NAMED: usize = 3;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Unsearched {
    large: Vec<String>,
    unreadable: Vec<String>,
    /// Outlined with parse errors: read only partly.
    partly: Vec<String>,
}

/// Why a file read with parse errors is named.
const PARTLY: &str = "past a parse error";

impl Unsearched {
    /// Notes `path` when its outline, `parsed_as` so, is one of a file
    /// that was not read.
    pub fn note(&mut self, path: &str, parsed_as: &str) {
        let kept = match parsed_as {
            LARGE => &mut self.large,
            UNREADABLE => &mut self.unreadable,
            _ => return,
        };
        kept.push(path.to_owned());
    }

    /// Notes `path`, whose outline had parse errors.
    pub fn note_parse_errors(&mut self, path: &str) {
        self.partly.push(path.to_owned());
    }

    /// Whether every file was read, those with parse errors partly.
    pub fn is_empty(&self) -> bool {
        self.large.is_empty() && self.unreadable.is_empty()
    }

    /// The files read only up to a parse error.
    pub fn partly(&self) -> &[String] {
        &self.partly
    }

    /// One line naming them, `None` when every file was searched; the files
    /// read partly only `with_partly`.
    pub fn line(&self, with_partly: bool) -> Option<String> {
        let large = format!("over {} MiB", MAX_PARSE_BYTES >> 20);
        let partly: &[String] = match with_partly {
            true => &self.partly,
            false => &[],
        };
        let kinds: Vec<String> = [
            (self.large.as_slice(), large.as_str()),
            (self.unreadable.as_slice(), UNREADABLE),
            (partly, PARTLY),
        ]
        .into_iter()
        .filter(|(paths, _)| !paths.is_empty())
        .map(|(paths, why)| format!("{} {why} ({})", paths.len(), named(paths)))
        .collect();
        (!kinds.is_empty()).then(|| format!("not read: {}", kinds.join("; ")))
    }

    /// `answer`, followed by the line naming them when there are any.
    pub fn after(&self, answer: String) -> String {
        joined(answer, self.line(false))
    }

    /// `answer`, which found nothing, followed by the line naming them and
    /// the files read partly.
    pub fn after_nothing_found(&self, answer: String) -> String {
        joined(answer, self.line(true))
    }
}

fn joined(answer: String, line: Option<String>) -> String {
    match line {
        Some(line) => format!("{answer}\n{line}"),
        None => answer,
    }
}

/// The first `NAMED` of `paths`, shown, and how many more there are.
pub(crate) fn named(paths: &[String]) -> String {
    let mut shown_paths: Vec<String> = paths.iter().take(NAMED).map(|path| shown(path)).collect();
    if paths.len() > NAMED {
        shown_paths.push(format!("{} more", paths.len() - NAMED));
    }
    shown_paths.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_searched_file_is_not_noted() {
        let mut unsearched = Unsearched::default();
        unsearched.note("a.ts", "typescript");
        assert!(unsearched.is_empty());
        assert_eq!(unsearched.line(true), None);
        assert_eq!(unsearched.after("found".into()), "found");
    }

    #[test]
    fn large_and_unreadable_files_are_named_and_past_three_counted() {
        let mut unsearched = Unsearched::default();
        for path in ["a.js", "b.js", "c.js", "d.js", "e.js"] {
            unsearched.note(path, LARGE);
        }
        unsearched.note("bad.ts", UNREADABLE);
        assert!(!unsearched.is_empty());
        assert_eq!(
            unsearched.after("no definition of `x`".into()),
            "no definition of `x`\nnot read: 5 over 1 MiB (a.js, b.js, c.js, 2 more); \
             1 unreadable (bad.ts)"
        );
    }

    #[test]
    fn only_the_kinds_there_are_named() {
        let mut unsearched = Unsearched::default();
        unsearched.note("bad.ts", UNREADABLE);
        assert_eq!(
            unsearched.line(false).unwrap(),
            "not read: 1 unreadable (bad.ts)"
        );
    }

    #[test]
    fn a_file_read_up_to_a_parse_error_is_named_only_when_nothing_was_found() {
        let mut unsearched = Unsearched::default();
        unsearched.note_parse_errors("broken.ts");
        assert!(unsearched.is_empty(), "it was read, partly");
        assert_eq!(unsearched.partly(), ["broken.ts"]);
        assert_eq!(unsearched.after("found".into()), "found");
        assert_eq!(
            unsearched.after_nothing_found("no definition of `x`".into()),
            "no definition of `x`\nnot read: 1 past a parse error (broken.ts)"
        );
        unsearched.note("big.ts", LARGE);
        assert_eq!(
            unsearched.after("found".into()),
            "found\nnot read: 1 over 1 MiB (big.ts)"
        );
        assert_eq!(
            unsearched.after_nothing_found("none".into()),
            "none\nnot read: 1 over 1 MiB (big.ts); 1 past a parse error (broken.ts)"
        );
    }
}
