//! Where a Rust file stands in its crate: the folder its crate's modules
//! are counted from, and its module path in it.

use super::super::stem;

/// Folders a crate's modules are counted from.
const ROOTS: &[&str] = &["src", "tests", "benches", "examples"];
/// The folder a package keeps its library's and main binary's source in.
const SOURCE_FOLDER: &str = "src";
/// The folder of a package's other binaries, each a crate of its own.
const BINARIES_FOLDER: &str = "bin";
/// Files that are their folder's module, or the crate's root.
const FOLDER_FILES: &[&str] = &["mod"];
const CRATE_FILES: &[&str] = &["lib", "main"];

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Module<'p> {
    /// `crates/x/src` of `crates/x/src/a/b.rs`; `""` outside every root.
    pub folder: String,
    /// `a::b` of `src/a/b.rs` and `src/a/b/mod.rs`; empty for the crate.
    pub path: Vec<&'p str>,
}

impl<'p> Module<'p> {
    pub fn of(file: &'p str) -> Module<'p> {
        let parts: Vec<&str> = file.split('/').collect();
        let from = parts
            .iter()
            .rposition(|part| ROOTS.contains(part))
            .map_or(0, |at| at + 1);
        let mut path: Vec<&str> = parts[from..parts.len() - 1].to_vec();
        let name = stem(file);
        let is_crate = path.is_empty() && CRATE_FILES.contains(&name);
        if !FOLDER_FILES.contains(&name) && !is_crate {
            path.push(name);
        }
        Module {
            folder: parts[..from].join("/"),
            path,
        }
    }

    pub fn is_crate(&self) -> bool {
        self.path.is_empty()
    }

    /// The module holding this one; none for the crate.
    pub fn parent(&self) -> Option<Module<'p>> {
        let (_, parent) = self.path.split_last()?;
        Some(Module {
            folder: self.folder.clone(),
            path: parent.to_vec(),
        })
    }

    /// The files this module may be written in.
    pub fn files(&self) -> Vec<String> {
        let names: Vec<String> = match self.path.join("/") {
            path if path.is_empty() => CRATE_FILES.iter().map(|f| format!("{f}.rs")).collect(),
            path => vec![format!("{path}.rs"), format!("{path}/mod.rs")],
        };
        names
            .iter()
            .map(|name| joined(&self.folder, name))
            .collect()
    }

    /// The folder of the package whose `src` this is.
    pub fn package(&self) -> Option<&str> {
        match self.folder.rsplit_once('/') {
            Some((package, SOURCE_FOLDER)) => Some(package),
            None if self.folder == SOURCE_FOLDER => Some(""),
            _ => None,
        }
    }
}

/// Whether `file` is in the crate whose root module is `root`: in its
/// folder, and neither another crate's root nor a binary of its own.
pub(super) fn in_crate(file: &str, root: &Module) -> bool {
    let module = Module::of(file);
    let binaries = joined(&root.folder, BINARIES_FOLDER);
    module.folder == root.folder && !module.is_crate() && !file.starts_with(&format!("{binaries}/"))
}

pub(super) fn joined(folder: &str, name: &str) -> String {
    match folder.is_empty() {
        true => name.to_owned(),
        false => format!("{folder}/{name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_its_module_from_the_crates_folder_on() {
        assert_eq!(Module::of("src/review/uses.rs").path, ["review", "uses"]);
        assert_eq!(Module::of("src/review/mod.rs").path, ["review"]);
        assert!(Module::of("crates/x/src/lib.rs").is_crate());
        assert_eq!(Module::of("crates/x/src/lib.rs").folder, "crates/x/src");
        assert!(Module::of("src/main.rs").is_crate());
        assert_eq!(Module::of("src/a/main.rs").path, ["a", "main"]);
        assert_eq!(Module::of("tests/review.rs").path, ["review"]);
        assert_eq!(Module::of("lib.rs").folder, "");
    }

    #[test]
    fn a_module_s_files_parent_and_package() {
        let cart = Module::of("crates/x/src/shop/cart.rs");
        assert_eq!(
            cart.files(),
            ["crates/x/src/shop/cart.rs", "crates/x/src/shop/cart/mod.rs"]
        );
        let shop = cart.parent().unwrap();
        assert_eq!(shop.path, ["shop"]);
        let root = shop.parent().unwrap();
        assert_eq!(
            root.files(),
            ["crates/x/src/lib.rs", "crates/x/src/main.rs"]
        );
        assert_eq!(root.parent(), None);
        assert_eq!(root.package(), Some("crates/x"));
        assert_eq!(Module::of("src/lib.rs").package(), Some(""));
        assert_eq!(Module::of("tests/a.rs").package(), None);
    }

    #[test]
    fn a_file_is_in_the_crate_of_its_folder_unless_a_root_or_a_binary() {
        let root = Module::of("src/lib.rs");
        assert!(in_crate("src/shop/cart.rs", &root));
        assert!(!in_crate("src/main.rs", &root), "another crate's root");
        assert!(!in_crate("src/bin/tool.rs", &root), "a binary of its own");
        assert!(!in_crate("tests/cart.rs", &root));
        assert!(!in_crate("crates/y/src/a.rs", &root));
    }
}
