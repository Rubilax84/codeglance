//! Walks a tree-sitter tree of JavaScript or TypeScript (the TypeScript
//! grammar extends the JavaScript one, so one walker reads both).

use super::{Symbol, SymbolKind};
use anyhow::{Context as _, Result};
use tree_sitter::{Language, Node, Parser};

const DEFAULT_EXPORT_NAME: &str = "default";
const CONSTRUCTOR: &str = "constructor";

pub fn symbols(language: &Language, source: &str) -> Result<Vec<Symbol>> {
    let mut parser = Parser::new();
    parser.set_language(language)?;
    let tree = parser.parse(source, None).context("the parser gave up")?;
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
            symbol.fields = self.fields(node);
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
            symbol.fields = self.fields(value);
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

    /// The fields of a class body, the constructor's parameter properties
    /// (`private readonly cart: Cart`) among them.
    fn fields(&self, class: Node) -> usize {
        let Some(body) = class.child_by_field_name("body") else {
            return 0;
        };
        let declared = named_children(body)
            .filter(|member| member.kind() == "public_field_definition")
            .count();
        let constructor = named_children(body).find(|member| {
            member.kind() == "method_definition"
                && member
                    .child_by_field_name("name")
                    .is_some_and(|name| self.text(name) == CONSTRUCTOR)
        });
        let properties = constructor
            .and_then(|c| c.child_by_field_name("parameters"))
            .map_or(0, |parameters| {
                named_children(parameters)
                    .filter(|parameter| is_property(*parameter))
                    .count()
            });
        declared + properties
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
        let text = self.text(node);
        let end = text.find(['(', ' ', '\n', '<']).unwrap_or(text.len());
        text[..end].to_owned()
    }

    fn mark_exported_later(&mut self) {
        for symbol in &mut self.symbols {
            if self.exported_later.contains(&symbol.name) {
                symbol.exported = true;
            }
        }
    }

    fn text(&self, node: Node) -> &str {
        node.utf8_text(self.source).unwrap_or("")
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

/// A constructor parameter that is a field too: `private cart: Cart`,
/// `readonly cart: Cart`.
fn is_property(parameter: Node) -> bool {
    let mut cursor = parameter.walk();
    parameter
        .children(&mut cursor)
        .any(|child| matches!(child.kind(), "accessibility_modifier" | "readonly"))
}

fn joined(decorators: Vec<String>) -> Option<String> {
    match decorators.is_empty() {
        true => None,
        false => Some(decorators.join(" ")),
    }
}

pub(super) fn named_children(node: Node) -> impl Iterator<Item = Node> {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.named_children(&mut cursor).collect();
    children.into_iter()
}
