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

/// Per-Tools index of code words used only for architecture maps. A file's
/// words remain useful when a different file introduces a new export.
#[derive(Default)]
pub(crate) struct Architecture {
    by_path: BTreeMap<String, (String, Vec<String>)>,
    retained: usize,
    naming: Naming,
}

fn storage(words: &[String]) -> usize {
    std::mem::size_of_val(words) + words.iter().map(String::capacity).sum::<usize>()
}

impl Architecture {
    fn forget(&mut self, path: &str) {
        if let Some((_, names)) = self.by_path.remove(path) {
            self.retained -= storage(&names);
            for word in names {
                if let Some(files) = self.naming.files.get_mut(&word) {
                    files.remove(path);
                }
            }
        }
    }

    pub(crate) fn refresh(
        &mut self,
        repo: &Repo,
        outlines: &Outlines,
        exports: &BTreeSet<&str>,
    ) -> Result<&Naming> {
        if self.by_path.is_empty() {
            self.naming = Naming::default();
        }
        self.naming
            .files
            .retain(|word, _| exports.contains(word.as_str()));
        for word in exports {
            if !self.naming.files.contains_key(*word) {
                let callers = self
                    .by_path
                    .iter()
                    .filter(|(_, (_, words))| {
                        words.binary_search_by(|s| s.as_str().cmp(word)).is_ok()
                    })
                    .map(|(path, _)| (path.clone(), 1))
                    .collect();
                self.naming.files.insert(word.to_string(), callers);
            }
        }
        let missing: Vec<_> = self
            .by_path
            .keys()
            .filter(|path| repo.blob(path).is_none())
            .cloned()
            .collect();
        for path in missing {
            self.forget(&path);
        }
        for (path, blob) in repo.files().filter(|(p, _)| outlines.defines(p)) {
            let previous = self.by_path.get(path).map(|(id, _)| id);
            if let crate::repo::Blob::Indexed(id) = blob
                && previous == Some(id)
            {
                continue;
            }
            let Ok(bytes) = repo.read(path) else {
                self.forget(path);
                continue;
            };
            let id = crate::hash::blob_sha1(&bytes);
            if previous == Some(&id) {
                continue;
            }
            self.forget(path);
            let text = String::from_utf8_lossy(&bytes);
            let names = words(&text).map(|(_, word)| word).collect::<BTreeSet<_>>();
            for word in &names {
                if let Some(files) = self.naming.files.get_mut(*word) {
                    files.insert(path.to_owned(), 1);
                }
            }
            let names = names.into_iter().map(str::to_owned).collect::<Vec<_>>();
            self.retained += storage(&names);
            // Fall back to a streaming count on large trees. Do not keep
            // unbounded vocabulary per open repository.
            if self.retained > 16 * 1024 * 1024 {
                *self = Self::default();
                self.naming = Naming::find(repo, outlines, exports)?;
                return Ok(&self.naming);
            }
            self.by_path.insert(path.to_owned(), (id, names));
        }
        self.naming.code_files = self.by_path.len();
        Ok(&self.naming)
    }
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
