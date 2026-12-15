//! Python, read with tree-sitter: top-level functions and classes,
//! methods and classes inside a class, decorators shown like Rust
//! attributes, and module-level UPPER_CASE constants - also those under an
//! `if`, `try` or `with` (`if TYPE_CHECKING:`, `try: import`), as far in as
//! `MOST_NESTED`. A leading `_` keeps a name private. A file nested deeper
//! than the parser follows is a tree of errors: its outermost definitions
//! are still read from it, never one nested inside as if it were top-level.

use super::nodes::{clip_decorator, joined, named_children, node_symbol, parse, text};
use super::{Outliner, Parsed, Symbol, SymbolKind, extension};
use crate::nesting::Depth;
use anyhow::Result;
use tree_sitter::{Language, Node};

const PYTHON_EXTENSIONS: &[&str] = &["py", "pyi"];
/// The statements whose blocks a definition may stand in, as if it stood
/// where the statement does.
const COMPOUND: &[&str] = &[
    "if_statement",
    "elif_clause",
    "else_clause",
    "try_statement",
    "except_clause",
    "finally_clause",
    "with_statement",
];
/// What the parser makes of a file it cannot fit in a tree.
const ERROR: &str = "ERROR";
/// The keywords that open a definition, in a tree of errors.
const OPENS: &[(&str, SymbolKind)] = &[("def", SymbolKind::Function), ("class", SymbolKind::Class)];

pub struct Python;

impl Outliner for Python {
    fn language(&self) -> &'static str {
        "python"
    }
    fn supports(&self, path: &str) -> bool {
        PYTHON_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn read(&self, source: &str) -> Result<Parsed> {
        let tree = parse(&Language::new(tree_sitter_python::LANGUAGE), source)?;
        let walker = Walker {
            source: source.as_bytes(),
        };
        let root = tree.root_node();
        let symbols = match root.kind() {
            ERROR => walker.recovered(root),
            _ => walker.block(root, Within::Module, Depth::top()),
        };
        Ok(Parsed::of(&tree, source, symbols))
    }
    fn grammar(&self) -> Option<Language> {
        Some(Language::new(tree_sitter_python::LANGUAGE))
    }
}

/// Inside a class, `def` is a method; inside a function, nothing is walked.
#[derive(Clone, Copy, PartialEq)]
enum Within {
    Module,
    Class,
}

struct Walker<'a> {
    source: &'a [u8],
}

impl Walker<'_> {
    fn block(&self, list: Node, within: Within, depth: Depth) -> Vec<Symbol> {
        named_children(list)
            .flat_map(|node| self.statement(node, within, depth))
            .collect()
    }

    fn statement(&self, node: Node, within: Within, depth: Depth) -> Vec<Symbol> {
        let one = match node.kind() {
            "decorated_definition" => self.decorated(node, within, depth),
            "function_definition" => self.function(node, within, &[]),
            "class_definition" => self.class(node, &[], depth),
            "expression_statement" if within == Within::Module => self.constant(node),
            kind if COMPOUND.contains(&kind) => return self.compound(node, within, depth),
            _ => None,
        };
        one.into_iter().collect()
    }

    /// The outermost definitions of a file the parser could not fit in a
    /// tree: what starts a line is read as at the top; a `def` or `class`
    /// the parser left in pieces runs to the next such line. One nested
    /// inside is an error's part like any other and is left out.
    fn recovered(&self, error: Node) -> Vec<Symbol> {
        let mut cursor = error.walk();
        let top: Vec<Node> = error
            .children(&mut cursor)
            .filter(|part| part.start_position().column == 0)
            .collect();
        let ends = top
            .iter()
            .skip(1)
            .map(|next| next.start_position().row)
            .chain(std::iter::once(last_line(error)));
        let mut cursor = error.walk();
        let parts: Vec<Node> = error.children(&mut cursor).collect();
        top.iter()
            .zip(ends)
            .flat_map(|(part, end_line)| match part.is_named() {
                true => self.statement(*part, Within::Module, Depth::top()),
                false => self.opened(*part, &parts, end_line).into_iter().collect(),
            })
            .collect()
    }

    /// The definition the keyword `keyword` opens, named by the part right
    /// after it among `parts`, up to `end_line`.
    fn opened(&self, keyword: Node, parts: &[Node], end_line: usize) -> Option<Symbol> {
        let (_, kind) = OPENS.iter().find(|(opens, _)| *opens == keyword.kind())?;
        let at = parts.iter().position(|part| *part == keyword)?;
        let name = parts.get(at + 1).filter(|n| n.kind() == "identifier")?;
        let name = text(*name, self.source);
        let mut symbol = node_symbol(*kind, name, keyword, !name.starts_with('_'));
        symbol.end_line = end_line;
        Some(symbol)
    }

    /// What the blocks and clauses of an `if`, `try` or `with` declare.
    fn compound(&self, node: Node, within: Within, depth: Depth) -> Vec<Symbol> {
        let Some(depth) = depth.deeper() else {
            return Vec::new();
        };
        named_children(node)
            .flat_map(|part| match part.kind() {
                "block" => self.block(part, within, depth),
                _ => self.statement(part, within, depth),
            })
            .collect()
    }

    fn decorated(&self, node: Node, within: Within, depth: Depth) -> Option<Symbol> {
        let decorators: Vec<Node> = named_children(node)
            .filter(|n| n.kind() == "decorator")
            .collect();
        let definition = node.child_by_field_name("definition")?;
        match definition.kind() {
            "function_definition" => self.function(definition, within, &decorators),
            "class_definition" => self.class(definition, &decorators, depth),
            _ => None,
        }
    }

    fn function(&self, node: Node, within: Within, decorators: &[Node]) -> Option<Symbol> {
        let kind = match within {
            Within::Module => SymbolKind::Function,
            Within::Class => SymbolKind::Method,
        };
        self.symbol(node, kind, decorators, Vec::new())
    }

    /// A class and what its body declares, unless that is nested past the
    /// limit.
    fn class(&self, node: Node, decorators: &[Node], depth: Depth) -> Option<Symbol> {
        let children = node
            .child_by_field_name("body")
            .zip(depth.deeper())
            .map(|(body, depth)| self.block(body, Within::Class, depth))
            .unwrap_or_default();
        self.symbol(node, SymbolKind::Class, decorators, children)
    }

    fn constant(&self, statement: Node) -> Option<Symbol> {
        let assignment = named_children(statement).find(|n| n.kind() == "assignment")?;
        let target = assignment.child_by_field_name("left")?;
        if target.kind() != "identifier" {
            return None;
        }
        let name = text(target, self.source);
        if !is_upper_case(name) {
            return None;
        }
        Some(node_symbol(
            SymbolKind::Const,
            name,
            statement,
            !name.starts_with('_'),
        ))
    }

    fn symbol(
        &self,
        node: Node,
        kind: SymbolKind,
        decorators: &[Node],
        children: Vec<Symbol>,
    ) -> Option<Symbol> {
        let name_node = node.child_by_field_name("name")?;
        let name = text(name_node, self.source);
        let start_line = decorators.first().unwrap_or(&node).start_position().row + 1;
        let name_line = name_node.start_position().row + 1;
        let labels = decorators
            .iter()
            .map(|d| clip_decorator(text(*d, self.source)))
            .collect();
        let mut symbol = node_symbol(kind, name, node, !name.starts_with('_'));
        symbol.decorator = joined(labels);
        symbol.start_line = start_line;
        symbol.name_line = (name_line != start_line).then_some(name_line);
        symbol.children = children;
        Some(symbol)
    }
}

/// The last line `node` holds: not the one after a final newline.
fn last_line(node: Node) -> usize {
    let end = node.end_position();
    end.row + usize::from(end.column > 0)
}

fn is_upper_case(name: &str) -> bool {
    let mut has_upper = false;
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            has_upper = true;
        } else if !ch.is_ascii_digit() && ch != '_' {
            return false;
        }
    }
    has_upper
}
