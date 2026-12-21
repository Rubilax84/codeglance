//! What the Rust importer reads beyond the file it judges, each file once:
//! the words a module's `pub use` statements pass on, and a package's name
//! in its `Cargo.toml`.

use crate::regions::CodeRegions;
use crate::repo::Repo;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

const MANIFEST: &str = "Cargo.toml";
const PACKAGE_TABLE: &str = "[package]";
const NAME_KEY: &str = "name";
/// What starts a `use` that passes its names on: `pub use`, `pub(crate) use`.
const PUBLIC: &str = "pub";
const USE: &str = "use";

pub(super) struct Sources<'a> {
    repo: &'a Repo,
    regions: &'a CodeRegions,
    passed_on: RefCell<HashMap<String, BTreeSet<String>>>,
    packages: RefCell<HashMap<String, Option<String>>>,
}

impl<'a> Sources<'a> {
    pub fn new(repo: &'a Repo, regions: &'a CodeRegions) -> Sources<'a> {
        Sources {
            repo,
            regions,
            passed_on: RefCell::new(HashMap::new()),
            packages: RefCell::new(HashMap::new()),
        }
    }

    /// Whether a `pub use` of `file` names `word`: `cart` of
    /// `pub use cart::total;`. A file git does not know names nothing.
    pub fn passes_on(&self, file: &str, word: &str) -> bool {
        if let Some(words) = self.passed_on.borrow().get(file) {
            return words.contains(word);
        }
        let words = self.public_use_words(file);
        let found = words.contains(word);
        self.passed_on.borrow_mut().insert(file.to_owned(), words);
        found
    }

    /// The name a package in `folder` is used by from its other crates:
    /// its `Cargo.toml`'s, `-` written `_`.
    pub fn package_name(&self, folder: &str) -> Option<String> {
        if let Some(known) = self.packages.borrow().get(folder) {
            return known.clone();
        }
        let manifest = super::module::joined(folder, MANIFEST);
        let name = self
            .repo
            .read(&manifest)
            .ok()
            .and_then(|bytes| package_name(&String::from_utf8_lossy(&bytes)));
        self.packages
            .borrow_mut()
            .insert(folder.to_owned(), name.clone());
        name
    }

    fn public_use_words(&self, file: &str) -> BTreeSet<String> {
        let Some(regions) = self.regions.of_path(self.repo, file) else {
            return BTreeSet::new();
        };
        let Ok(bytes) = self.repo.read(file) else {
            return BTreeSet::new();
        };
        let text = String::from_utf8_lossy(&bytes);
        regions
            .imports
            .iter()
            .filter_map(|range| text.get(range.clone()))
            .filter(|statement| is_public_use(statement))
            .flat_map(|statement| statement.split(|c: char| !c.is_alphanumeric() && c != '_'))
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

/// Whether an import statement is a `use` that passes its names on. A
/// `pub mod cart;` declares a module and passes on nothing of it.
fn is_public_use(statement: &str) -> bool {
    let Some(rest) = statement.strip_prefix(PUBLIC) else {
        return false;
    };
    let rest = rest.trim_start();
    let item = match rest.strip_prefix('(') {
        Some(scope) => scope.split_once(')').map_or("", |(_, item)| item),
        None => rest,
    };
    item.split_whitespace().next() == Some(USE)
}

/// `name` of a manifest's `[package]` table, `-` written `_`.
fn package_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == PACKAGE_TABLE;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if in_package && key.trim() == NAME_KEY {
            let name = value.trim().trim_matches('"').replace('-', "_");
            return (!name.is_empty()).then_some(name);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_public_use_passes_names_on_and_a_public_module_or_a_private_use_does_not() {
        assert!(is_public_use("pub use cart::total;"));
        assert!(is_public_use("pub(crate) use cart::total;"));
        assert!(is_public_use("pub(in crate::shop)\n    use cart::total;"));
        assert!(!is_public_use("pub mod cart;"));
        assert!(!is_public_use("pub(crate) mod cart;"));
        assert!(!is_public_use("use cart::total;"));
        assert!(!is_public_use("pub(crate"));
    }

    #[test]
    fn a_package_s_name_is_read_from_its_table_only() {
        let manifest = "[workspace]\nname = \"no\"\n\n[package]\nversion = \"1\"\nname = \"code-glance\"\n\n[dependencies]\nname = \"no\"\n";
        assert_eq!(package_name(manifest).as_deref(), Some("code_glance"));
        assert_eq!(package_name("[dependencies]\nname = \"x\"\n"), None);
        assert_eq!(package_name("[package]\nname = \"\"\n"), None);
    }
}
