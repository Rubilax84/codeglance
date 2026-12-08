//! Walks a tree-sitter tree of JavaScript or TypeScript (the TypeScript
//! grammar extends the JavaScript one, so one walker reads both).

use super::{Symbol, SymbolKind, state};
use anyhow::{Context as _, Result};
use tree_sitter::{Language, Node, Parser, Tree};

const DEFAULT_EXPORT_NAME: &str = "default";
pub(super) const CONSTRUCTOR: &str = "constructor";
/// A longer attribute or decorator is cut here.
const ATTRIBUTE_MAX_CHARS: usize = 40;
const CUT: &str = "…";

pub(super) fn parse(language: &Language, source: &str) -> Result<Tree> {
    let mut parser = Parser::new();
    parser.set_language(language)?;
    parser.parse(source, None).context("the parser gave up")
}

pub fn symbols(language: &Language, source: &str) -> Result<Vec<Symbol>> {
    let tree = parse(language, source)?;
    let mut walker = Walker {
        source: source.as_bytes(),
        symbols: Vec::new(),
        exported_later: Vec::new(),
    };
    for node in named_children(tree.root_node()) {
        walker.statement(node, &Enclosing::default());
    }
    walker.mark_exported_later();
    Ok(walker.symbols)
}

/// What an enclosing `export` statement adds to the declaration in it.
#[derive(Default, Clone)]
struct Enclosing {
    exported: bool,
    decorators: Vec<String>,
    /// The line the `export` (with its decorators) starts on.
    start_row: Option<usize>,
}

struct Walker<'a> {
    source: &'a [u8],
    symbols: Vec<Symbol>,
    /// Names in `export { a, b }` and `export default a`.
    exported_later: Vec<String>,
}

impl Walker<'_> {
    fn statement(&mut self, node: Node, context: &Enclosing) {
        let kind = match node.kind() {
            "export_statement" => return self.export(node),
            "ambient_declaration" => {
                for inner in named_children(node) {
                    self.statement(inner, context);
                }
                return;
            }
            "lexical_declaration" | "variable_declaration" => {
                return self.variables(node, context);
            }
            "class_declaration" | "abstract_class_declaration" => SymbolKind::Class,
            "interface_declaration" => SymbolKind::Interface,
            "type_alias_declaration" => SymbolKind::Type,
            "enum_declaration" => SymbolKind::Enum,
            "function_declaration" | "generator_function_declaration" | "function_signature" => {
                SymbolKind::Function
            }
            _ => return,
        };
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let name = self.text(name).to_owned();
        let children = match kind {
            SymbolKind::Class => self.members(node),
            _ => Vec::new(),
        };
        let mut symbol = self.symbol(kind, name, node, context);
        symbol.decorator = joined([context.decorators.clone(), self.decorators(node)].concat());
        symbol.children = children;
        if kind == SymbolKind::Class {
            state::count(&mut symbol, node, self.source);
        }
        self.symbols.push(symbol);
    }

    fn export(&mut self, node: Node) {
        let context = Enclosing {
            exported: true,
            decorators: self.decorators(node),
            start_row: Some(node.start_position().row),
        };
        if let Some(declaration) = node.child_by_field_name("declaration") {
            return self.statement(declaration, &context);
        }
        if let Some(value) = node.child_by_field_name("value") {
            return self.default_export(value, node, &context);
        }
        if node.child_by_field_name("source").is_some() {
            return;
        }
        for clause in named_children(node).filter(|n| n.kind() == "export_clause") {
            for specifier in named_children(clause) {
                if let Some(name) = specifier.child_by_field_name("name") {
                    self.exported_later.push(self.text(name).to_owned());
                }
            }
        }
    }

    fn default_export(&mut self, value: Node, statement: Node, context: &Enclosing) {
        let kind = match value.kind() {
            "identifier" => return self.exported_later.push(self.text(value).to_owned()),
            "arrow_function" | "function_expression" | "function" => SymbolKind::Function,
            "class" => SymbolKind::Class,
            _ => return,
        };
        let name = value
            .child_by_field_name("name")
            .map_or(DEFAULT_EXPORT_NAME, |name| self.text(name))
            .to_owned();
        let mut symbol = self.symbol(kind, name, statement, context);
        if kind == SymbolKind::Class {
            symbol.children = self.members(value);
            state::count(&mut symbol, value, self.source);
        }
        self.symbols.push(symbol);
    }

    fn variables(&mut self, node: Node, context: &Enclosing) {
        let declarators: Vec<Node> = named_children(node)
            .filter(|n| n.kind() == "variable_declarator")
            .collect();
        let single = declarators.len() == 1;
        for declarator in declarators {
            let Some(name) = declarator.child_by_field_name("name") else {
                continue;
            };
            if name.kind() != "identifier" {
                continue;
            }
            let name = self.text(name).to_owned();
            let symbol = match single {
                true => self.symbol(SymbolKind::Const, name, node, context),
                false => {
                    let inner = Enclosing {
                        start_row: None,
                        ..context.clone()
                    };
                    self.symbol(SymbolKind::Const, name, declarator, &inner)
                }
            };
            self.symbols.push(symbol);
        }
    }

    /// Methods, the constructor, getters and setters of a class body.
    fn members(&self, class: Node) -> Vec<Symbol> {
        let Some(body) = class.child_by_field_name("body") else {
            return Vec::new();
        };
        let mut members = Vec::new();
        // The TypeScript grammar puts a method's decorators before it in the body.
        let mut pending = Enclosing::default();
        for member in named_children(body) {
            match member.kind() {
                "decorator" => {
                    pending.start_row.get_or_insert(member.start_position().row);
                    pending.decorators.push(self.decorator(member));
                }
                "method_definition" | "method_signature" | "abstract_method_signature" => {
                    if let Some(name) = member.child_by_field_name("name") {
                        let name = self.text(name).to_owned();
                        let kind = method_kind(member, &name);
                        let mut symbol = self.symbol(kind, name, member, &pending);
                        pending.decorators.extend(self.decorators(member));
                        symbol.decorator = joined(std::mem::take(&mut pending.decorators));
                        members.push(symbol);
                    }
                    pending = Enclosing::default();
                }
                _ => pending = Enclosing::default(),
            }
        }
        members
    }

    fn symbol(&self, kind: SymbolKind, name: String, node: Node, context: &Enclosing) -> Symbol {
        let start_line = context.start_row.unwrap_or(node.start_position().row) + 1;
        let name_line = node
            .child_by_field_name("name")
            .map(|name| name.start_position().row + 1)
            .filter(|line| *line != start_line);
        Symbol {
            kind,
            name,
            exported: context.exported,
            decorator: None,
            start_line,
            end_line: node.end_position().row + 1,
            name_line,
            children: Vec::new(),
            fields: 0,
            deps: 0,
        }
    }

    fn decorators(&self, node: Node) -> Vec<String> {
        named_children(node)
            .filter(|n| n.kind() == "decorator")
            .map(|n| self.decorator(n))
            .collect()
    }

    /// `@Component({...})` is shown as `@Component`.
    fn decorator(&self, node: Node) -> String {
        decorator_name(self.text(node))
    }

    fn mark_exported_later(&mut self) {
        for symbol in &mut self.symbols {
            if self.exported_later.contains(&symbol.name) {
                symbol.exported = true;
            }
        }
    }

    fn text(&self, node: Node) -> &str {
        text(node, self.source)
    }
}

fn method_kind(member: Node, name: &str) -> SymbolKind {
    let mut cursor = member.walk();
    let accessor = member
        .children(&mut cursor)
        .find(|child| matches!(child.kind(), "get" | "set"))
        .map(|child| child.kind());
    match (accessor, name) {
        (Some("get"), _) => SymbolKind::Getter,
        (Some("set"), _) => SymbolKind::Setter,
        (_, CONSTRUCTOR) => SymbolKind::Constructor,
        _ => SymbolKind::Method,
    }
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
