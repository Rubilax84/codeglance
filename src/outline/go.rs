//! Go, read with tree-sitter: top-level functions, methods wrapped under
//! an `impl` of their receiver type (so `Type.Method` resolves them),
//! structs, interfaces, other type declarations, and top-level const/var.

use super::nodes::{named_children, node_symbol, parse, text};
use super::{Outliner, Parsed, Symbol, SymbolKind, extension};
use anyhow::Result;
use tree_sitter::{Language, Node};

const GO_EXTENSIONS: &[&str] = &["go"];

pub struct Go;

impl Outliner for Go {
    fn language(&self) -> &'static str {
        "go"
    }
    fn supports(&self, path: &str) -> bool {
        GO_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn read(&self, source: &str) -> Result<Parsed> {
        let tree = parse(&Language::new(tree_sitter_go::LANGUAGE), source)?;
        let walker = Walker {
            source: source.as_bytes(),
        };
        Ok(Parsed::of(
            &tree,
            source,
            walker.declarations(tree.root_node()),
        ))
    }
    fn grammar(&self) -> Option<Language> {
        Some(Language::new(tree_sitter_go::LANGUAGE))
    }
}

struct Walker<'a> {
    source: &'a [u8],
}

impl Walker<'_> {
    fn declarations(&self, root: Node) -> Vec<Symbol> {
        let mut out = Vec::new();
        for node in named_children(root) {
            match node.kind() {
                "function_declaration" => out.extend(self.function(node)),
                "method_declaration" => out.extend(self.method(node)),
                "type_declaration" => self.types(node, &mut out),
                "const_declaration" => self.values(node, SymbolKind::Const, &mut out),
                "var_declaration" => self.values(node, SymbolKind::Static, &mut out),
                _ => {}
            }
        }
        out
    }

    fn function(&self, node: Node) -> Option<Symbol> {
        let name = text(node.child_by_field_name("name")?, self.source);
        Some(plain(SymbolKind::Function, name, node, 0))
    }

    fn method(&self, node: Node) -> Option<Symbol> {
        let receiver = self.receiver_type(node)?;
        let name = text(node.child_by_field_name("name")?, self.source);
        let mut impl_sym = node_symbol(SymbolKind::Impl, receiver, node, false);
        impl_sym
            .children
            .push(plain(SymbolKind::Method, name, node, 0));
        Some(impl_sym)
    }

    fn types(&self, node: Node, out: &mut Vec<Symbol>) {
        for child in named_children(node) {
            match child.kind() {
                "type_spec" => {
                    let Some(name_node) = child.child_by_field_name("name") else {
                        continue;
                    };
                    let name = text(name_node, self.source);
                    let ty = child.child_by_field_name("type");
                    let (kind, field_count) = match ty.map(|n| n.kind()) {
                        Some("struct_type") => (SymbolKind::Struct, ty.map_or(0, struct_fields)),
                        Some("interface_type") => (SymbolKind::Interface, 0),
                        _ => (SymbolKind::Type, 0),
                    };
                    out.push(plain(kind, name, child, field_count));
                }
                "type_alias" => {
                    if let Some(name_node) = child.child_by_field_name("name") {
                        out.push(plain(
                            SymbolKind::Type,
                            text(name_node, self.source),
                            child,
                            0,
                        ));
                    }
                }
                _ => {}
            }
        }
    }

    fn values(&self, node: Node, kind: SymbolKind, out: &mut Vec<Symbol>) {
        for child in named_children(node) {
            match child.kind() {
                "const_spec" | "var_spec" => self.value_spec(child, kind, out),
                "var_spec_list" => self.values(child, kind, out),
                _ => {}
            }
        }
    }

    fn value_spec(&self, spec: Node, kind: SymbolKind, out: &mut Vec<Symbol>) {
        let mut cursor = spec.walk();
        // `commaSep1` in tree-sitter-go attaches the "name" field to `,` tokens too.
        for id in spec
            .children_by_field_name("name", &mut cursor)
            .filter(|node| node.kind() == "identifier")
        {
            let name = text(id, self.source);
            if name != "_" {
                out.push(plain(kind, name, spec, 0));
            }
        }
    }

    fn receiver_type(&self, node: Node) -> Option<String> {
        let params = node.child_by_field_name("receiver")?;
        let param = named_children(params).find(|n| n.kind() == "parameter_declaration")?;
        let ty = param.child_by_field_name("type")?;
        Some(self.type_name(ty))
    }

    /// Strips `*`, parentheses and generic type arguments from a receiver type.
    fn type_name(&self, node: Node) -> String {
        let inner = match node.kind() {
            "pointer_type" | "parenthesized_type" => node.named_child(0),
            "generic_type" => node.child_by_field_name("type"),
            _ => None,
        };
        match inner {
            Some(inner) => self.type_name(inner),
            None => text(node, self.source).to_owned(),
        }
    }
}

fn plain(kind: SymbolKind, name: &str, node: Node, fields: usize) -> Symbol {
    let mut symbol = node_symbol(kind, name, node, is_exported(name));
    symbol.fields = fields;
    symbol
}

fn is_exported(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

/// Named fields of a Go struct; embedded types have no `field_identifier`.
fn struct_fields(struct_type: Node) -> usize {
    let Some(list) = named_children(struct_type).find(|n| n.kind() == "field_declaration_list")
    else {
        return 0;
    };
    named_children(list)
        .filter(|n| n.kind() == "field_declaration")
        .map(|decl| {
            named_children(decl)
                .filter(|n| n.kind() == "field_identifier")
                .count()
        })
        .sum()
}
