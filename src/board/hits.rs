//! The others' claims a change of one file meets, and how each is said:
//! after an edit and before a commit alike.

use super::entry::Entry;
use super::item::Item;
use super::overlap::{Overlap, Symbols, overlap};
use super::view::{session_part, shown};
use crate::diff::Lines;
use crate::neighbours::short;

/// A claim a change meets, by the item of it that it meets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit<'a> {
    pub claim: &'a Entry,
    pub item: &'a str,
    /// Whether the item's symbol was found now; a claim of a whole file
    /// always is.
    pub found: bool,
}

impl Hit<'_> {
    /// `codex 9 · session 1a2b3c4d claimed src/a.ts#Cart.total (not found
    /// now): "why"`, the why cut at `chars`.
    pub fn line(&self, chars: usize) -> String {
        let why = match self.claim.text.is_empty() {
            true => String::new(),
            false => format!(": \"{}\"", shown(&short(&self.claim.text, chars))),
        };
        format!(
            "{}{} claimed {}{}{why}",
            shown(&self.claim.by),
            session_part(self.claim.session.as_deref()),
            shown(self.item),
            match self.found {
                true => "",
                false => " (not found now)",
            }
        )
    }
}

/// Whether `claim` names `path`, a symbol of it or a folder holding it:
/// only then is a change of the file worth placing.
pub fn in_file(claim: &Entry, path: &str) -> bool {
    claim.files.iter().any(|item| Item::of(item).covers(path))
}

/// The `claims` the `changed` lines of `path` meet, each item once.
pub fn hits<'a>(
    claims: &'a [Entry],
    path: &str,
    changed: &[Lines],
    symbols: &dyn Symbols,
) -> Vec<Hit<'a>> {
    claims
        .iter()
        .flat_map(|claim| claim.files.iter().map(move |item| (claim, item)))
        .filter_map(
            |(claim, item)| match overlap(item, path, changed, symbols) {
                Overlap::Apart => None,
                met => Some(Hit {
                    claim,
                    item,
                    found: met == Overlap::Meets,
                }),
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Total;

    impl Symbols for Total {
        fn lines_of(&self, _path: &str, symbol: &str) -> Vec<Lines> {
            match symbol {
                "Cart.total" => vec![Lines { start: 10, end: 20 }],
                "Cart.add" => vec![Lines { start: 1, end: 8 }],
                _ => Vec::new(),
            }
        }
    }

    fn claim(by: &str, files: &[&str], why: &str) -> Entry {
        Entry::claim(
            by,
            files.iter().map(|f| f.to_string()).collect(),
            why,
            1,
            9,
            None,
        )
        .unwrap()
    }

    #[test]
    fn a_change_meets_the_items_it_crosses_and_says_who_and_why() {
        let claims = vec![
            claim("codex 9", &["a.ts#Cart.total", "b.ts"], "totals"),
            claim("gemini 3", &["a.ts#Cart.gone"], ""),
            claim("aider", &["a.ts#Cart.add", "c.ts"], ""),
        ];
        let lines: Vec<String> = hits(&claims, "a.ts", &[Lines { start: 12, end: 12 }], &Total)
            .iter()
            .map(|hit| hit.line(200))
            .collect();
        assert_eq!(
            lines,
            [
                "codex 9 claimed a.ts#Cart.total: \"totals\"",
                "gemini 3 claimed a.ts#Cart.gone (not found now)"
            ]
        );
        assert!(hits(&claims, "d.ts", &[Lines::WHOLE], &Total).is_empty());
        assert!(in_file(&claims[0], "b.ts") && in_file(&claims[0], "a.ts"));
        assert!(!in_file(&claims[2], "b.ts"));
        let folder = claim("codex 9", &["src/"], "");
        assert!(in_file(&folder, "src/deep/a.ts"));
        assert!(!in_file(&folder, "lib/a.ts"));
        assert_eq!(
            hits(&[folder], "src/a.ts", &[Lines::WHOLE], &Total).len(),
            1
        );
    }

    #[test]
    fn a_hit_names_the_session_short_and_shows_only_text() {
        let claim = claim("codex\u{1b} 9", &["a.ts"], "why\u{7}")
            .with_session(Some("0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f"));
        let claims = [claim];
        let hit = hits(&claims, "a.ts", &[Lines::WHOLE], &Total)[0];
        assert_eq!(
            hit.line(200),
            "codex\u{FFFD} 9 · session 0b7d3c1e claimed a.ts: \"why\u{FFFD}\""
        );
    }
}
