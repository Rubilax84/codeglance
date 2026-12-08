//! Python, read with tree-sitter: top-level functions and classes,
//! methods inside a class, decorators shown like Rust attributes, and
//! module-level UPPER_CASE constants. A leading `_` keeps a name private.

use super::syntax::{clip_decorator, joined, named_children, node_symbol, parse, text};
use super::{Outliner, Symbol, SymbolKind, extension};
use anyhow::Result;
use tree_sitter::{Language, Node};

const PYTHON_EXTENSIONS: &[&str] = &["py", "pyi"];

pub struct Python;

impl Outliner for Python {
    fn language(&self) -> &'static str {
        "python"
    }
    fn supports(&self, path: &str) -> bool {
        PYTHON_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn outline(&self, source: &str) -> Result<Vec<Symbol>> {
        let tree = parse(&Language::new(tree_sitter_python::LANGUAGE), source)?;
        let walker = Walker {
            source: source.as_bytes(),
        };
        Ok(walker.block(tree.root_node(), Within::Module))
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
    fn block(&self, list: Node, within: Within) -> Vec<Symbol> {
        named_children(list)
            .filter_map(|node| self.statement(node, within))
            .collect()
    }

    fn statement(&self, node: Node, within: Within) -> Option<Symbol> {
        match node.kind() {
            "decorated_definition" => self.decorated(node, within),
            "function_definition" => self.function(node, within, &[]),
            "class_definition" if within == Within::Module => self.class(node, &[]),
            "expression_statement" if within == Within::Module => self.constant(node),
            _ => None,
        }
    }

    fn decorated(&self, node: Node, within: Within) -> Option<Symbol> {
        let decorators: Vec<Node> = named_children(node)
            .filter(|n| n.kind() == "decorator")
            .collect();
        let definition = node.child_by_field_name("definition")?;
        match definition.kind() {
            "function_definition" => self.function(definition, within, &decorators),
            "class_definition" if within == Within::Module => self.class(definition, &decorators),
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

    fn class(&self, node: Node, decorators: &[Node]) -> Option<Symbol> {
        let children = node
            .child_by_field_name("body")
            .map(|body| self.block(body, Within::Class))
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
