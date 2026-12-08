//! Rust: a module is named in a `use` (`use crate::cart::Cart`), in a
//! path (`cart::total()`), reached from a child module by `super::`, or
//! through its parent's `pub use` (`pub use cart::total;` in `shop/mod.rs`,
//! then `use crate::shop::total`). A crate's root (`lib.rs`, `main.rs`) is
//! reached by `crate::` from inside the crate, and by the package's name
//! from its other crates (`main.rs` of a library, `tests/`).

mod module;
mod sources;

use super::{Facts, Importer, has_extension};
use crate::regions::CodeRegions;
use crate::repo::Repo;
use module::{Module, in_crate};
use sources::Sources;

const EXTENSIONS: &[&str] = &["rs"];
const PARENT: &str = "super";
/// How a file names the root of its own crate.
const CRATE: &str = "crate";
/// How many `pub use` steps up from the module are followed.
const REEXPORTS_FOLLOWED: usize = 1;

pub struct Rust<'a> {
    sources: Sources<'a>,
}

impl<'a> Rust<'a> {
    pub fn new(repo: &'a Repo, regions: &'a CodeRegions) -> Rust<'a> {
        Rust {
            sources: Sources::new(repo, regions),
        }
    }

    /// Whether `using` names `module` (or is a child of it that names
    /// `super`), or a module that passes it on, `steps` re-exports up at
    /// most.
    fn reaches(&self, using: &str, facts: &Facts, module: &Module, steps: usize) -> bool {
        let child = Module::of(using)
            .parent()
            .is_some_and(|parent| &parent == module);
        let named = match module.path.last() {
            Some(name) => names(facts, name),
            None => self.reaches_root(using, facts, module),
        };
        (child && facts.path_words.contains(PARENT))
            || named
            || (steps > 0
                && self
                    .passed_on(module)
                    .is_some_and(|parent| self.reaches(using, facts, &parent, steps - 1)))
    }

    /// The parent of `module`, when one of its files passes `module` on.
    fn passed_on<'m>(&self, module: &Module<'m>) -> Option<Module<'m>> {
        let name = module.path.last()?;
        let parent = module.parent()?;
        let passes = parent
            .files()
            .iter()
            .any(|file| self.sources.passes_on(file, name));
        passes.then_some(parent)
    }

    /// `crate::` from inside the crate, the package's name from outside.
    fn reaches_root(&self, using: &str, facts: &Facts, root: &Module) -> bool {
        if in_crate(using, root) {
            return names(facts, CRATE);
        }
        root.package()
            .and_then(|package| self.sources.package_name(package))
            .is_some_and(|name| names(facts, &name))
    }
}

impl Importer for Rust<'_> {
    fn reads(&self, path: &str) -> bool {
        has_extension(path, EXTENSIONS)
    }

    fn imports(&self, using: &str, facts: &Facts, defining: &str) -> bool {
        self.reaches(using, facts, &Module::of(defining), REEXPORTS_FOLLOWED)
    }
}

/// Whether a `use` or a path of the file names `word`.
fn names(facts: &Facts, word: &str) -> bool {
    facts.imported_words.contains(word) || facts.path_words.contains(word)
}
