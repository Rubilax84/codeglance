//! Walks a tree-sitter tree of JavaScript or TypeScript (the TypeScript
//! grammar extends the JavaScript one, so one walker reads both). A
//! TypeScript `namespace`, `module 'x'` and `declare global` hold what
//! they declare, as far in as `MOST_NESTED`.

use super::nodes::{decorator_name, joined, named_children, parse, text};
use super::pattern::bound_names;
use super::{Parsed, Symbol, SymbolKind, state};
use crate::nesting::Depth;
use anyhow::Result;
use tree_sitter::{Language, Node};

const DEFAULT_EXPORT_NAME: &str = "default";
pub(super) const CONSTRUCTOR: &str = "constructor";
/// The name of what `declare global { ... }` declares.
const GLOBAL_NAME: &str = "global";
/// What a module name written as a string is quoted with.
const QUOTES: &[char] = &['\'', '"', '`'];

pub fn symbols(language: &Language, source: &str) -> Result<Parsed> {
    let tree = parse(language, source)?;
    let symbols = Walker::new(source.as_bytes(), Depth::top()).walk(tree.root_node());
    Ok(Parsed::of(&tree, source, symbols))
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
    /// How deep in namespaces the statements walked are.
    depth: Depth,
}

impl<'a> Walker<'a> {
    fn new(source: &'a [u8], depth: Depth) -> Walker<'a> {
        Walker {
            source,
            symbols: Vec::new(),
            exported_later: Vec::new(),
            depth,
        }
    }

    /// The symbols the statements of `block` declare.
    fn walk(mut self, block: Node) -> Vec<Symbol> {
        for node in named_children(block) {
            self.statement(node, &Enclosing::default());
        }
        self.mark_exported_later();
        self.symbols
    }

    fn statement(&mut self, node: Node, context: &Enclosing) {
        let kind = match node.kind() {
            "export_statement" => return self.export(node),
            "ambient_declaration" => {
                for inner in named_children(node) {
                    match inner.kind() {
                        "statement_block" => {
                            self.namespace(GLOBAL_NAME.to_owned(), node, Some(inner), context)
                        }
                        _ => self.statement(inner, context),
                    }
                }
                return;
            }
            // A namespace at the top of a file parses as an expression;
            // no other expression declares anything.
            "expression_statement" => {
                for inner in named_children(node) {
                    self.statement(inner, context);
                }
                return;
            }
            "internal_module" | "module" => {
                let Some(name) = node.child_by_field_name("name") else {
                    return;
                };
                let name = self.text(name).trim_matches(QUOTES).to_owned();
                let body = node.child_by_field_name("body");
                return self.namespace(name, node, body, context);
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

    /// A namespace named `name` and what its `body` declares, unless that
    /// is nested past the limit.
    fn namespace(&mut self, name: String, node: Node, body: Option<Node>, context: &Enclosing) {
        let mut symbol = self.symbol(SymbolKind::Module, name, node, context);
        if let (Some(body), Some(depth)) = (body, self.depth.deeper()) {
            symbol.children = Walker::new(self.source, depth).walk(body);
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
        let kind = declared_kind(node);
        let inner = Enclosing {
            start_row: None,
            ..context.clone()
        };
        for declarator in declarators {
            let Some(target) = declarator.child_by_field_name("name") else {
                continue;
            };
            // One declarator spans the declaration; of several, each its own.
            let (span, context) = match single {
                true => (node, context),
                false => (declarator, &inner),
            };
            for name in bound_names(target) {
                let name = self.text(name).to_owned();
                let symbol = self.symbol(kind, name, span, context);
                self.symbols.push(symbol);
            }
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

/// The kind a variable declaration's keyword gives: `let` and `var` as
/// written, `const` (and anything else) as a constant.
fn declared_kind(declaration: Node) -> SymbolKind {
    match declaration.child(0).map(|keyword| keyword.kind()) {
        Some("let") => SymbolKind::Let,
        Some("var") => SymbolKind::Var,
        _ => SymbolKind::Const,
    }
}
