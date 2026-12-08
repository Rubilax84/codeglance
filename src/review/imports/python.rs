//! Python: a module is named in an import, `import shop.cart`,
//! `from shop.cart import Cart` or `from . import cart`.

use super::{Facts, Importer, folder, has_extension, stem};

const EXTENSIONS: &[&str] = &["py", "pyi"];
/// The file that is its folder's package.
const PACKAGE_FILE: &str = "__init__";

pub struct Python;

impl Importer for Python {
    fn reads(&self, path: &str) -> bool {
        has_extension(path, EXTENSIONS)
    }

    fn imports(&self, _using: &str, facts: &Facts, defining: &str) -> bool {
        let module = match stem(defining) {
            PACKAGE_FILE => stem(folder(defining)),
            file => file,
        };
        !module.is_empty() && facts.imported_words.contains(module)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_or_its_package_is_named_in_an_import() {
        let facts = |words: &[&str]| Facts {
            imported_words: words.iter().map(|w| w.to_string()).collect(),
            ..Facts::default()
        };
        assert!(Python.imports("b.py", &facts(&["shop", "cart", "Cart"]), "shop/cart.py"));
        assert!(Python.imports("b.py", &facts(&["shop"]), "shop/__init__.py"));
        assert!(!Python.imports("b.py", &facts(&["shop"]), "shop/cart.py"));
    }
}
