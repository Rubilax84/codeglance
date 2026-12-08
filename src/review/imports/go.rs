//! Go: a package is its folder; the files of one folder see each other's
//! names, and another imports the folder by a path ending in its name.

use super::{Facts, Importer, folder, has_extension, stem};

const EXTENSIONS: &[&str] = &["go"];

pub struct Go;

impl Importer for Go {
    fn reads(&self, path: &str) -> bool {
        has_extension(path, EXTENSIONS)
    }

    fn imports(&self, using: &str, facts: &Facts, defining: &str) -> bool {
        let package = folder(defining);
        folder(using) == package
            || facts
                .sources
                .iter()
                .any(|source| !package.is_empty() && stem(&source.spec) == stem(package))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::Source;

    #[test]
    fn a_package_is_its_folder_or_an_import_path_ending_in_its_name() {
        let facts = |specs: &[&str]| Facts {
            sources: specs
                .iter()
                .map(|spec| Source {
                    spec: spec.to_string(),
                    reexport: false,
                })
                .collect(),
            ..Facts::default()
        };
        assert!(Go.imports("shop/till.go", &facts(&[]), "shop/cart.go"));
        assert!(Go.imports("main.go", &facts(&["example.com/x/shop"]), "shop/cart.go"));
        assert!(!Go.imports("main.go", &facts(&["fmt"]), "shop/cart.go"));
    }
}
