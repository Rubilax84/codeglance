//! Rust: a module is named in a `use` (`use crate::cart::Cart`), in a
//! path (`cart::total()`), or reached from a child module by `super::`.

use super::{Facts, Importer, has_extension, stem};

const EXTENSIONS: &[&str] = &["rs"];
/// Folders a crate's modules are counted from.
const ROOTS: &[&str] = &["src", "tests", "benches", "examples"];
/// Files that are their folder's module, or the crate's root.
const FOLDER_FILES: &[&str] = &["mod"];
const CRATE_FILES: &[&str] = &["lib", "main"];
const PARENT: &str = "super";

pub struct Rust;

impl Importer for Rust {
    fn reads(&self, path: &str) -> bool {
        has_extension(path, EXTENSIONS)
    }

    fn imports(&self, using: &str, facts: &Facts, defining: &str) -> bool {
        let defined = module(defining);
        let Some(name) = defined.last() else {
            return false;
        };
        let child = module_parent(&module(using)) == defined.as_slice();
        facts.imported_words.contains(*name)
            || facts.path_words.contains(*name)
            || (child && facts.path_words.contains(PARENT))
    }
}

/// `src/a/b.rs` and `src/a/b/mod.rs` are `a::b`; `src/lib.rs` is the crate.
fn module(path: &str) -> Vec<&str> {
    let parts: Vec<&str> = path.split('/').collect();
    let from = parts
        .iter()
        .rposition(|part| ROOTS.contains(part))
        .map_or(0, |at| at + 1);
    let mut module: Vec<&str> = parts[from..parts.len() - 1].to_vec();
    let file = stem(path);
    let is_crate = module.is_empty() && CRATE_FILES.contains(&file);
    if !FOLDER_FILES.contains(&file) && !is_crate {
        module.push(file);
    }
    module
}

fn module_parent<'m>(module: &'m [&'m str]) -> &'m [&'m str] {
    module.split_last().map_or(&[], |(_, parent)| parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_its_module_from_the_crates_folder_on() {
        assert_eq!(module("src/review/uses.rs"), ["review", "uses"]);
        assert_eq!(module("src/review/mod.rs"), ["review"]);
        assert_eq!(module("crates/x/src/lib.rs"), Vec::<&str>::new());
        assert_eq!(module("src/main.rs"), Vec::<&str>::new());
        assert_eq!(module("src/a/main.rs"), ["a", "main"]);
        assert_eq!(module("tests/review.rs"), ["review"]);
    }

    fn facts(imported: &[&str], paths: &[&str]) -> Facts {
        Facts {
            exact: true,
            imported_words: imported.iter().map(|w| w.to_string()).collect(),
            path_words: paths.iter().map(|w| w.to_string()).collect(),
            ..Facts::default()
        }
    }

    #[test]
    fn a_module_is_imported_by_a_use_a_path_or_super_from_a_child() {
        let cart = "src/shop/cart.rs";
        let imports = |using: &str, facts: Facts| Rust.imports(using, &facts, cart);
        assert!(imports(
            "src/main.rs",
            facts(&["crate", "shop", "cart", "Cart"], &[])
        ));
        assert!(imports("src/main.rs", facts(&[], &["cart"])));
        assert!(imports("src/shop/cart/price.rs", facts(&[], &["super"])));
        assert!(
            !imports("src/shop/till.rs", facts(&[], &["super"])),
            "a sibling's super is shop"
        );
        assert!(!imports("src/main.rs", facts(&["shop"], &["shop"])));
        assert!(!Rust.imports("src/main.rs", &facts(&["crate"], &["crate"]), "src/lib.rs"));
    }
}
