//! What reaches a definition from outside the code: an entry file a tool
//! or a runtime loads by its name, a name a runtime calls, an attribute or
//! a decorator a framework or the compiler acts on.

use crate::outline::Symbol;

/// Files a build, a runtime or a package loads by their names.
const ENTRY_FILES: &[&str] = &[
    "main.rs",
    "lib.rs",
    "build.rs",
    "main.go",
    "__init__.py",
    "__main__.py",
    "main.py",
    "manage.py",
    "setup.py",
    "conftest.py",
    "public-api.ts",
    "public_api.ts",
    "main.ts",
];
/// The stem of a module's entry file in JavaScript and TypeScript.
const INDEX: &str = "index.";
/// Names a runtime calls by themselves.
const ENTRY_NAMES: &[&str] = &["main", "init", "__init__", "setup", "teardown"];
/// Rust attributes that change how an item is checked or built, never who
/// calls it.
const INERT_ATTRIBUTES: &[&str] = &[
    "derive",
    "allow",
    "expect",
    "warn",
    "deny",
    "must_use",
    "inline",
    "cold",
    "doc",
    "non_exhaustive",
    "repr",
    "deprecated",
    "rustfmt",
];
const ATTRIBUTE: &str = "#[";
const DECORATOR: char = '@';

pub fn is_entry_file(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    ENTRY_FILES.contains(&file) || file.starts_with(INDEX)
}

/// A definition called by its name from outside the code, or marked for a
/// framework or the compiler by something other than an inert attribute.
pub fn is_wired(symbol: &Symbol) -> bool {
    ENTRY_NAMES.contains(&symbol.name.as_str())
        || symbol.decorator.as_deref().is_some_and(acts_on_it)
}

/// Whether `decorator` (every attribute or decorator above a definition)
/// holds one that is not inert.
fn acts_on_it(decorator: &str) -> bool {
    decorator.contains(DECORATOR)
        || decorator.split(ATTRIBUTE).skip(1).any(|attribute| {
            let name: String = attribute
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            !INERT_ATTRIBUTES.contains(&name.as_str())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attribute_that_only_checks_or_builds_an_item_does_not_wire_it() {
        for inert in [
            "#[derive(Debug, Clone)]",
            "#[allow(dead_code)] #[must_use]",
            "",
        ] {
            assert!(!acts_on_it(inert), "{inert}");
        }
        for wired in [
            "#[tokio::main]",
            "#[derive(Debug)] #[no_mangle]",
            "#[cfg(feature = \"x\")]",
            "@Component({})",
            "@app.route('/')",
        ] {
            assert!(acts_on_it(wired), "{wired}");
        }
    }

    #[test]
    fn entry_files_are_told_by_their_names_wherever_they_are() {
        for entry in [
            "src/main.rs",
            "lib.rs",
            "pkg/__init__.py",
            "src/index.ts",
            "a/index.js",
        ] {
            assert!(is_entry_file(entry), "{entry}");
        }
        for other in [
            "src/mains.rs",
            "src/library.rs",
            "src/indexes.ts",
            "src/reindex.ts",
        ] {
            assert!(!is_entry_file(other), "{other}");
        }
    }
}
