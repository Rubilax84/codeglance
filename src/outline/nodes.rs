//! What every tree-sitter outliner does with a node: parse the source,
//! read a node's text and children, make a symbol of it, and show its
//! decorators or attributes short.

use super::{Symbol, SymbolKind};
use anyhow::{Context as _, Result};
use tree_sitter::{Language, Node, Parser, Tree};

/// A longer attribute or decorator is cut here.
const ATTRIBUTE_MAX_CHARS: usize = 40;
pub(super) const CUT: &str = "…";

pub(super) fn parse(language: &Language, source: &str) -> Result<Tree> {
    let mut parser = Parser::new();
    parser.set_language(language)?;
    parser.parse(source, None).context("the parser gave up")
}

/// `@Component({...})` as `@Component`: the text up to its arguments.
pub(super) fn decorator_name(text: &str) -> String {
    let end = text.find(['(', ' ', '\n', '<']).unwrap_or(text.len());
    text[..end].to_owned()
}

pub(super) fn joined(decorators: Vec<String>) -> Option<String> {
    match decorators.is_empty() {
        true => None,
        false => Some(decorators.join(" ")),
    }
}

/// Collapses whitespace to one line and cuts past `ATTRIBUTE_MAX_CHARS`.
pub(super) fn clip_decorator(raw: &str) -> String {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(ATTRIBUTE_MAX_CHARS) {
        Some((cut, _)) => format!("{}{CUT}", text[..cut].trim_end()),
        None => text,
    }
}

pub(super) fn text<'s>(node: Node, source: &'s [u8]) -> &'s str {
    node.utf8_text(source).unwrap_or("")
}

pub(super) fn named_children(node: Node) -> impl Iterator<Item = Node> {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.named_children(&mut cursor).collect();
    children.into_iter()
}

pub(super) fn node_symbol(
    kind: SymbolKind,
    name: impl Into<String>,
    node: Node,
    exported: bool,
) -> Symbol {
    Symbol {
        kind,
        name: name.into(),
        exported,
        decorator: None,
        start_line: node.start_position().row + 1,
        end_line: node.end_position().row + 1,
        name_line: None,
        children: Vec::new(),
        fields: 0,
        deps: 0,
    }
}
