//! The code files a search through outlines could not look into: too
//! large to outline, or unreadable. A definition there is one the answer
//! does not hold, so the answer names them rather than say "no definition"
//! as if every file had been read.

use crate::outline::{LARGE, UNREADABLE};
use crate::outlines::MAX_PARSE_BYTES;
use crate::shown::shown;

/// The most paths of one kind named; the rest are counted.
const NAMED: usize = 3;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Unsearched {
    large: Vec<String>,
    unreadable: Vec<String>,
}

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

    pub fn is_empty(&self) -> bool {
        self.large.is_empty() && self.unreadable.is_empty()
    }

    /// One line naming them, `None` when every file was searched.
    pub fn line(&self) -> Option<String> {
        let large = format!("over {} MiB", MAX_PARSE_BYTES >> 20);
        let kinds: Vec<String> = [
            (&self.large, large.as_str()),
            (&self.unreadable, UNREADABLE),
        ]
        .into_iter()
        .filter(|(paths, _)| !paths.is_empty())
        .map(|(paths, why)| format!("{} {why} ({})", paths.len(), named(paths)))
        .collect();
        (!kinds.is_empty()).then(|| format!("not read: {}", kinds.join("; ")))
    }

    /// `answer`, followed by the line naming them when there are any.
    pub fn after(&self, answer: String) -> String {
        match self.line() {
            Some(line) => format!("{answer}\n{line}"),
            None => answer,
        }
    }
}

/// The first `NAMED` of `paths`, and how many more there are.
fn named(paths: &[String]) -> String {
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
        assert_eq!(unsearched.line(), None);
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
            unsearched.line().unwrap(),
            "not read: 1 unreadable (bad.ts)"
        );
    }
}
