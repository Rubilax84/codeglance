//! Rust, read with tree-sitter: the items of a file, the methods of an
//! `impl` or a `trait`, and the items of an inline `mod`. An `impl` is
//! named by its type (`Cart`, or `Display for Cart`), so `Cart.total`
//! finds a method in either. The attributes above an item are its
//! decorators, and it starts at the first of them, as a decorated class
//! does.

use super::syntax::named_children;
use super::{Outliner, Symbol, SymbolKind, extension};
use anyhow::{Context as _, Result};
use tree_sitter::{Language, Node, Parser};

const RUST_EXTENSIONS: &[&str] = &["rs"];
/// The visibility that makes an item public; `pub(crate)` stays inside.
const PUBLIC: &str = "pub";
/// A longer attribute (a `derive` of ten traits) is cut here.
const ATTRIBUTE_MAX_CHARS: usize = 40;
const CUT: &str = "…";

pub struct Rust;

impl Outliner for Rust {
    fn language(&self) -> &'static str {
        "rust"
    }
    fn supports(&self, path: &str) -> bool {
        RUST_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn outline(&self, source: &str) -> Result<Vec<Symbol>> {
        let mut parser = Parser::new();
        parser.set_language(&Language::new(tree_sitter_rust::LANGUAGE))?;
        let tree = parser.parse(source, None).context("the parser gave up")?;
        let walker = Walker {
            source: source.as_bytes(),
        };
        Ok(walker.items(tree.root_node(), Within::Module))
    }
}

/// What a list of items belongs to: in an `impl` or a `trait` a function
/// is a method.
#[derive(Clone, Copy, PartialEq)]
enum Within {
    Module,
    Type,
}

struct Walker<'a> {
    source: &'a [u8],
}

impl Walker<'_> {
    /// The items of `list`, each with the attributes right above it; a
    /// comment between them keeps them together.
    fn items(&self, list: Node, within: Within) -> Vec<Symbol> {
        let mut items = Vec::new();
        let mut attributes = Vec::new();
        for node in named_children(list) {
            match node.kind() {
                "attribute_item" => attributes.push(node),
                "line_comment" | "block_comment" => {}
                _ => {
                    items.extend(self.item(node, within, &attributes));
                    attributes.clear();
                }
            }
        }
        items
    }

    fn item(&self, node: Node, within: Within, attributes: &[Node]) -> Option<Symbol> {
        let kind = match node.kind() {
            "function_item" | "function_signature_item" => match within {
                Within::Type => SymbolKind::Method,
                Within::Module => SymbolKind::Function,
            },
            "struct_item" | "union_item" => SymbolKind::Struct,
            "enum_item" => SymbolKind::Enum,
            "trait_item" => SymbolKind::Trait,
            "impl_item" => SymbolKind::Impl,
            "mod_item" => SymbolKind::Module,
            "const_item" => SymbolKind::Const,
            "static_item" => SymbolKind::Static,
            "type_item" | "associated_type" => SymbolKind::Type,
            "macro_definition" => SymbolKind::Macro,
            _ => return None,
        };
        let body = node.child_by_field_name("body");
        let children = match kind {
            SymbolKind::Impl | SymbolKind::Trait => body.map(|b| self.items(b, Within::Type)),
            // `mod cart;` is only where the file `cart.rs` comes in.
            SymbolKind::Module => Some(self.items(body?, Within::Module)),
            _ => None,
        };
        let name = match kind {
            SymbolKind::Impl => self.impl_name(node)?,
            _ => self.text(node.child_by_field_name("name")?).to_owned(),
        };
        let start_line = attributes.first().unwrap_or(&node).start_position().row + 1;
        let name_line = node
            .child_by_field_name("name")
            .unwrap_or(node)
            .start_position()
            .row
            + 1;
        let labels: Vec<String> = attributes.iter().map(|a| self.attribute(*a)).collect();
        Some(Symbol {
            kind,
            name,
            exported: self.public(node),
            decorator: (!labels.is_empty()).then(|| labels.join(" ")),
            start_line,
            end_line: node.end_position().row + 1,
            name_line: (name_line != start_line).then_some(name_line),
            children: children.unwrap_or_default(),
            fields: match kind {
                SymbolKind::Struct => body.map_or(0, fields),
                _ => 0,
            },
            deps: 0,
        })
    }

    /// `Cart` for `impl<T> Cart<T>`, `Display for Cart` for a trait's.
    fn impl_name(&self, node: Node) -> Option<String> {
        let own = self.type_name(node.child_by_field_name("type")?);
        Some(match node.child_by_field_name("trait") {
            Some(of) => format!("{} for {own}", self.text(of)),
            None => own,
        })
    }

    /// A type by its own name: no type arguments, no module path.
    fn type_name(&self, node: Node) -> String {
        let inner = match node.kind() {
            "generic_type" => node.child_by_field_name("type"),
            "scoped_type_identifier" => node.child_by_field_name("name"),
            _ => None,
        };
        match inner {
            Some(inner) => self.type_name(inner),
            None => self.text(node).to_owned(),
        }
    }

    fn public(&self, node: Node) -> bool {
        named_children(node).any(|n| n.kind() == "visibility_modifier" && self.text(n) == PUBLIC)
    }

    /// `#[derive(Debug, Clone)]` whole, on one line, cut past
    /// `ATTRIBUTE_MAX_CHARS`.
    fn attribute(&self, node: Node) -> String {
        let text = self
            .text(node)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        match text.char_indices().nth(ATTRIBUTE_MAX_CHARS) {
            Some((cut, _)) => format!("{}{CUT}", text[..cut].trim_end()),
            None => text,
        }
    }

    fn text(&self, node: Node) -> &str {
        node.utf8_text(self.source).unwrap_or("")
    }
}

/// The named fields of a struct's body; a tuple struct's are not named.
fn fields(body: Node) -> usize {
    named_children(body)
        .filter(|n| n.kind() == "field_declaration")
        .count()
}
