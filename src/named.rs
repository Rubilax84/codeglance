//! Which files name which definitions: one pass over every file of code,
//! each split into identifiers and looked up in the set of names asked, so
//! the cost is the size of the code, whatever the number of names. A name
//! in a comment or a string counts too, and so does another symbol of the
//! same name: what it says is approximate, a ranking (`ranked`) or a
//! suspicion (`dead`), never a reference list (that is `review`'s).

use crate::outlines::Outlines;
use crate::repo::Repo;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

/// Each name asked with, for each file of code it stands in, how many
/// times.
#[derive(Debug, Default)]
pub struct Naming {
    files: BTreeMap<String, BTreeMap<String, usize>>,
    /// How many files of code were read.
    code_files: usize,
}

impl Naming {
    /// Where each of `names` stands in the code of `repo`: a file past
    /// `MAX_PARSE_BYTES` is left out, as the outlines leave it.
    pub fn find(repo: &Repo, outlines: &Outlines, names: &BTreeSet<&str>) -> Result<Naming> {
        let mut naming = Naming::default();
        if names.is_empty() {
            return Ok(naming);
        }
        let code = repo
            .files()
            .map(|(path, _)| path)
            .filter(|path| outlines.defines(path));
        for path in code {
            let Ok(bytes) = repo.read(path) else {
                continue;
            };
            naming.code_files += 1;
            let text = String::from_utf8_lossy(&bytes);
            for (_, word) in words(&text).filter(|(_, word)| names.contains(word)) {
                *naming
                    .files
                    .entry(word.to_owned())
                    .or_default()
                    .entry(path.to_owned())
                    .or_default() += 1;
            }
        }
        Ok(naming)
    }

    /// How many files of code were read: what a name's count is out of.
    pub fn code_files(&self) -> usize {
        self.code_files
    }

    /// The files other than `path` that name `name`.
    pub fn other_files<'n>(&'n self, name: &str, path: &'n str) -> impl Iterator<Item = &'n str> {
        self.files
            .get(name)
            .into_iter()
            .flat_map(|files| files.keys())
            .map(String::as_str)
            .filter(move |file| *file != path)
    }

    /// How many times `path` names `name`, its declarations included.
    pub fn in_file(&self, name: &str, path: &str) -> usize {
        self.files
            .get(name)
            .and_then(|files| files.get(path))
            .copied()
            .unwrap_or(0)
    }
}

/// Words of letters, digits, `_` and `$`, as a TypeScript or Rust name is
/// spelled, with the byte each starts at.
pub fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = None;
    let mut chars = text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')));
    std::iter::from_fn(move || {
        for (at, c) in chars.by_ref() {
            let inside = is_word_char(c);
            match (inside, start) {
                (true, None) => start = Some(at),
                (false, Some(from)) => {
                    start = None;
                    return Some((from, &text[from..at]));
                }
                _ => {}
            }
        }
        None
    })
}

pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_identifiers_with_the_byte_each_starts_at() {
        let found: Vec<(usize, &str)> = words("this.$save(_order, saveOrder2) // x").collect();
        assert_eq!(
            found,
            [
                (0, "this"),
                (5, "$save"),
                (11, "_order"),
                (19, "saveOrder2"),
                (34, "x")
            ]
        );
    }
}
