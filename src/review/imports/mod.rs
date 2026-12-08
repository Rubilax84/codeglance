//! Whether a file imports the module a definition is in: each language
//! has its own way to say so, and one `Importer` a language answers for it.
//! A use in such a file is a use; the same name elsewhere is a name only.

mod go;
mod python;
mod rust;
mod typescript;

use super::uses::Facts;
use crate::outline::extension;
use crate::regions::CodeRegions;
use crate::repo::Repo;
use std::cell::RefCell;
use std::collections::HashMap;

/// One language's imports.
pub trait Importer {
    /// Whether this language holds the file `path`.
    fn reads(&self, path: &str) -> bool;
    /// Whether `using`, whose facts are `facts`, imports the module of the
    /// file `defining`.
    fn imports(&self, using: &str, facts: &Facts, defining: &str) -> bool;
}

/// Every language's importer, each answer kept: a file asked about one
/// definition once a name it spells.
pub struct Imports<'a> {
    importers: Vec<Box<dyn Importer + 'a>>,
    answers: RefCell<HashMap<(String, String), bool>>,
}

impl<'a> Imports<'a> {
    pub fn standard(repo: &'a Repo, regions: &'a CodeRegions) -> Imports<'a> {
        Imports {
            importers: vec![
                Box::new(typescript::TypeScript::new(repo, regions)),
                Box::new(rust::Rust::new(repo, regions)),
                Box::new(python::Python),
                Box::new(go::Go),
            ],
            answers: RefCell::new(HashMap::new()),
        }
    }

    /// False across languages, and for a language no importer reads.
    pub fn imports(&self, using: &str, facts: &Facts, defining: &str) -> bool {
        let key = (using.to_owned(), defining.to_owned());
        if let Some(known) = self.answers.borrow().get(&key) {
            return *known;
        }
        let answer = self.importers.iter().any(|importer| {
            importer.reads(using)
                && importer.reads(defining)
                && importer.imports(using, facts, defining)
        });
        self.answers.borrow_mut().insert(key, answer);
        answer
    }
}

/// Whether the extension of `path` is one of `extensions`.
fn has_extension(path: &str, extensions: &[&str]) -> bool {
    extensions.contains(&extension(path).as_str())
}

/// The folder of `path`, `""` at the root.
fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The name of `path` without its folder and its extension.
fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split_once('.').map_or(name, |(stem, _)| stem)
}
