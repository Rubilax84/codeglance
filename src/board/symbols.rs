//! Where a claimed symbol stands now, from the outline of the file as it is
//! read: from the working tree after an edit, from the index before a
//! commit. Each file is read and outlined once, and only when a claim of
//! one of its symbols is judged.

use super::overlap::Symbols;
use crate::body::Wanted;
use crate::diff::Lines;
use crate::find::matches;
use crate::outline::{Outliners, Symbol};
use crate::outlines::{MAX_PARSE_BYTES, parse};
use crate::regular_file::read_regular;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

/// Reads a file of the repository by its path from the top level; `None`
/// when it is not there or larger than an outline reads.
pub trait Source {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
}

/// The files of the working tree under `root`.
pub struct Worktree(pub PathBuf);

impl Source for Worktree {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        read_regular(&self.0.join(path), MAX_PARSE_BYTES as u64)
    }
}

pub struct Outlined<S: Source> {
    source: S,
    outliners: OnceCell<Outliners>,
    read: RefCell<HashMap<String, Vec<Symbol>>>,
}

impl<S: Source> Outlined<S> {
    pub fn new(source: S) -> Self {
        Outlined {
            source,
            outliners: OnceCell::new(),
            read: RefCell::new(HashMap::new()),
        }
    }

    fn symbols_of(&self, path: &str) -> Vec<Symbol> {
        if let Some(known) = self.read.borrow().get(path) {
            return known.clone();
        }
        let symbols = self
            .source
            .read(path)
            .map(|bytes| {
                parse(
                    self.outliners.get_or_init(Outliners::standard),
                    path,
                    &bytes,
                )
                .symbols
            })
            .unwrap_or_default();
        self.read
            .borrow_mut()
            .insert(path.to_owned(), symbols.clone());
        symbols
    }
}

impl<S: Source> Symbols for Outlined<S> {
    /// `Class.method` as `read_symbol` takes it; Rust's `Type::method` too.
    fn lines_of(&self, path: &str, symbol: &str) -> Vec<Lines> {
        let asked = symbol.replace("::", ".");
        let wanted = Wanted::parse(&asked);
        matches(wanted.name, path, &self.symbols_of(path))
            .into_iter()
            .filter(|definition| wanted.is(definition))
            .map(|definition| Lines {
                start: definition.line,
                end: definition.end_line,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CART: &str = "export class Cart {\n  add(x: number) {\n    return x;\n  }\n\n  total() {\n    return 1;\n  }\n}\n";

    struct Given(&'static str);

    impl Source for Given {
        fn read(&self, path: &str) -> Option<Vec<u8>> {
            (path == "src/cart.ts").then(|| self.0.as_bytes().to_vec())
        }
    }

    #[test]
    fn a_symbol_is_placed_by_the_outline_as_read_symbol_names_it() {
        let symbols = Outlined::new(Given(CART));
        let at = |symbol| symbols.lines_of("src/cart.ts", symbol);
        assert_eq!(at("Cart.total"), [Lines { start: 6, end: 8 }]);
        assert_eq!(at("Cart.add"), [Lines { start: 2, end: 4 }]);
        assert_eq!(at("Cart"), [Lines { start: 1, end: 9 }]);
        assert_eq!(at("total"), [Lines { start: 6, end: 8 }], "a bare name");
        assert!(at("Cart.tot").is_empty(), "exact names only");
        assert!(at("Other.total").is_empty(), "in its own class");
        assert!(symbols.lines_of("src/gone.ts", "Cart").is_empty());
    }

    #[test]
    fn a_rust_method_is_named_with_a_dot_or_with_two_colons() {
        struct Lib;
        impl Source for Lib {
            fn read(&self, _path: &str) -> Option<Vec<u8>> {
                Some(b"struct Parser;\n\nimpl Parser {\n    fn parse(&self) {}\n}\n".to_vec())
            }
        }
        let symbols = Outlined::new(Lib);
        let parse = [Lines { start: 4, end: 4 }];
        assert_eq!(symbols.lines_of("src/lib.rs", "Parser.parse"), parse);
        assert_eq!(symbols.lines_of("src/lib.rs", "Parser::parse"), parse);
    }

    #[test]
    fn the_working_tree_is_read_under_its_root_and_a_file_too_large_is_not() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.ts"), CART).unwrap();
        let tree = Worktree(dir.path().to_path_buf());
        assert_eq!(tree.read("a.ts").unwrap(), CART.as_bytes());
        assert!(tree.read("b.ts").is_none());
        std::fs::write(dir.path().join("big.ts"), vec![b'x'; MAX_PARSE_BYTES + 1]).unwrap();
        assert!(tree.read("big.ts").is_none());
        let moved = Outlined::new(Worktree(dir.path().to_path_buf()));
        assert_eq!(
            moved.lines_of("a.ts", "Cart.total"),
            [Lines { start: 6, end: 8 }]
        );
    }

    #[test]
    fn a_fifo_in_the_working_tree_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        crate::regular_file::tests::fifo(dir.path(), "pipe.ts");
        let tree = Worktree(dir.path().to_path_buf());
        assert!(crate::regular_file::tests::within_bound(move || tree.read("pipe.ts")).is_none());
    }
}
