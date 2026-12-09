//! What an outliner read from a file: its symbols, and whether the parser
//! met a syntax error on the way. A file with one (an edit half done,
//! merge conflict markers) is a tree of errors from there on, and the
//! definitions after it are not in the outline: the tools say so rather
//! than answer from it as if it were whole.

use super::Symbol;
use tree_sitter::Tree;

#[derive(Debug, Default)]
pub struct Parsed {
    pub symbols: Vec<Symbol>,
    /// Whether the source did not parse cleanly, so `symbols` may lack some.
    pub errors: bool,
}

impl Parsed {
    /// Symbols read from a source that has no syntax to break.
    pub fn whole(symbols: Vec<Symbol>) -> Parsed {
        Parsed {
            symbols,
            errors: false,
        }
    }

    /// Symbols read from `tree`, which had errors when its root has one.
    pub fn of(tree: &Tree, symbols: Vec<Symbol>) -> Parsed {
        Parsed {
            symbols,
            errors: tree.root_node().has_error(),
        }
    }
}
