//! Java, read with tree-sitter: classes, interfaces, enums, records and
//! annotation types with the types nested in them, their constructors and
//! methods, and `static final` fields as constants. A record is a class
//! and an annotation type an interface; `public` is shown as `export`
//! (and a member of an interface is public unless it says `private`).
//! Other fields are counted in `fields`, not listed, as in TypeScript.

use super::nodes::{decorator_name, joined, named_children, node_symbol, parse, text};
use super::{Outliner, Parsed, Symbol, SymbolKind, extension};
use crate::nesting::Depth;
use anyhow::Result;
use tree_sitter::{Language, Node};

const JAVA_EXTENSIONS: &[&str] = &["java"];
/// A field with one of these is injected: a dependency, not state.
const INJECTION_ANNOTATIONS: &[&str] = &["@Autowired", "@Inject", "@Resource"];
/// Constructor parameters typed with these are values, not dependencies.
const VALUE_TYPES: &[&str] = &[
    "String",
    "Object",
    "Number",
    "Boolean",
    "Character",
    "Byte",
    "Short",
    "Integer",
    "Long",
    "Float",
    "Double",
    "List",
    "Set",
    "Map",
    "Collection",
    "Optional",
];

pub struct Java;

impl Outliner for Java {
    fn language(&self) -> &'static str {
        "java"
    }
    fn supports(&self, path: &str) -> bool {
        JAVA_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn read(&self, source: &str) -> Result<Parsed> {
        let tree = parse(&Language::new(tree_sitter_java::LANGUAGE), source)?;
        let walker = Walker {
            source: source.as_bytes(),
        };
        let symbols = named_children(tree.root_node())
            .filter_map(|node| walker.type_declaration(node, false, Depth::top()))
            .collect();
        Ok(Parsed::of(&tree, source, symbols))
    }
    fn grammar(&self) -> Option<Language> {
        Some(Language::new(tree_sitter_java::LANGUAGE))
    }
}

/// What a type keeps, counted as `Symbol::fields` and `Symbol::deps`.
#[derive(Default)]
struct Kept {
    fields: usize,
    /// Injected fields.
    injected: usize,
    /// The dependencies of the constructor with the most.
    constructed: usize,
}

struct Walker<'a> {
    source: &'a [u8],
}

impl Walker<'_> {
    fn type_declaration(&self, node: Node, in_interface: bool, depth: Depth) -> Option<Symbol> {
        let (kind, is_interface) = match node.kind() {
            "class_declaration" | "record_declaration" => (SymbolKind::Class, false),
            "enum_declaration" => (SymbolKind::Enum, false),
            "interface_declaration" | "annotation_type_declaration" => {
                (SymbolKind::Interface, true)
            }
            _ => return None,
        };
        let mut symbol = self.symbol(kind, node, node.child_by_field_name("name")?, in_interface);
        let mut kept = Kept::default();
        if let Some(body) = node.child_by_field_name("body") {
            kept = self.members(body, is_interface, &mut symbol.children, depth);
        }
        if let Some(components) = node.child_by_field_name("parameters") {
            kept.fields += named_children(components).count();
        }
        symbol.fields = kept.fields;
        symbol.deps = kept.injected + kept.constructed;
        Some(symbol)
    }

    /// The members of a type at `depth`; a type nested in it past
    /// `MOST_NESTED` is left out.
    fn members(&self, body: Node, in_interface: bool, out: &mut Vec<Symbol>, depth: Depth) -> Kept {
        let mut kept = Kept::default();
        for member in member_nodes(body) {
            match member.kind() {
                "method_declaration" | "annotation_type_element_declaration" => {
                    out.extend(self.named(SymbolKind::Method, member, in_interface));
                }
                "constructor_declaration" => {
                    out.extend(self.named(SymbolKind::Constructor, member, in_interface));
                    kept.constructed = kept.constructed.max(self.dependencies(member));
                }
                "compact_constructor_declaration" => {
                    out.extend(self.named(SymbolKind::Constructor, member, in_interface));
                }
                "field_declaration" | "constant_declaration" => {
                    self.fields(member, in_interface, out, &mut kept);
                }
                _ => out.extend(
                    depth
                        .deeper()
                        .and_then(|d| self.type_declaration(member, in_interface, d)),
                ),
            }
        }
        kept
    }

    fn named(&self, kind: SymbolKind, node: Node, in_interface: bool) -> Option<Symbol> {
        Some(self.symbol(kind, node, node.child_by_field_name("name")?, in_interface))
    }

    /// A `static final` field, or any field of an interface, is a constant
    /// per name it declares; any other is counted once per name.
    fn fields(&self, node: Node, in_interface: bool, out: &mut Vec<Symbol>, kept: &mut Kept) {
        let modifiers = modifiers(node);
        let constant = node.kind() == "constant_declaration"
            || (has_modifier(modifiers, "static") && has_modifier(modifiers, "final"));
        let mut cursor = node.walk();
        let names: Vec<Node> = node
            .children_by_field_name("declarator", &mut cursor)
            .filter_map(|declarator| declarator.child_by_field_name("name"))
            .collect();
        if constant {
            out.extend(
                names
                    .into_iter()
                    .map(|name| self.symbol(SymbolKind::Const, node, name, in_interface)),
            );
        } else if self.is_injected(modifiers) {
            kept.injected += names.len();
        } else {
            kept.fields += names.len();
        }
    }

    fn symbol(&self, kind: SymbolKind, node: Node, name: Node, in_interface: bool) -> Symbol {
        let modifiers = modifiers(node);
        let public = has_modifier(modifiers, "public")
            || (in_interface && !has_modifier(modifiers, "private"));
        let mut symbol = node_symbol(kind, text(name, self.source), node, public);
        let name_line = name.start_position().row + 1;
        symbol.name_line = Some(name_line).filter(|line| *line != symbol.start_line);
        symbol.decorator = joined(self.annotations(modifiers));
        symbol
    }

    fn annotations(&self, modifiers: Option<Node>) -> Vec<String> {
        modifiers
            .into_iter()
            .flat_map(named_children)
            .filter(|n| matches!(n.kind(), "annotation" | "marker_annotation"))
            .map(|n| decorator_name(text(n, self.source)))
            .collect()
    }

    fn is_injected(&self, modifiers: Option<Node>) -> bool {
        self.annotations(modifiers)
            .iter()
            .any(|a| INJECTION_ANNOTATIONS.contains(&a.as_str()))
    }

    /// The parameters of a constructor typed with a class: `Repo repo`,
    /// `Cache<User> cache`, not `int n`, `String name` or `List<Item>`.
    fn dependencies(&self, constructor: Node) -> usize {
        constructor
            .child_by_field_name("parameters")
            .into_iter()
            .flat_map(named_children)
            .filter(|p| p.kind() == "formal_parameter")
            .filter_map(|p| p.child_by_field_name("type"))
            .filter_map(|ty| class_name(ty, self.source))
            .filter(|name| !VALUE_TYPES.contains(name))
            .count()
    }
}

/// The members of a class, interface, annotation or enum body; an enum's
/// are inside its `enum_body_declarations`, after the constants.
fn member_nodes(body: Node) -> Vec<Node> {
    named_children(body)
        .flat_map(|child| match child.kind() {
            "enum_body_declarations" => named_children(child).collect(),
            _ => vec![child],
        })
        .collect()
}

fn modifiers(node: Node) -> Option<Node> {
    named_children(node).find(|n| n.kind() == "modifiers")
}

fn has_modifier(modifiers: Option<Node>, word: &str) -> bool {
    modifiers.is_some_and(|node| {
        let mut cursor = node.walk();
        node.children(&mut cursor).any(|child| child.kind() == word)
    })
}

/// `Repo` of `Repo`, `Cache<User>` and `pkg.Repo`; none for a primitive or an array.
fn class_name<'s>(ty: Node, source: &'s [u8]) -> Option<&'s str> {
    match ty.kind() {
        "type_identifier" => Some(text(ty, source)),
        "generic_type" => class_name(ty.named_child(0)?, source),
        "scoped_type_identifier" => {
            let last = ty.named_child_count().checked_sub(1)?;
            class_name(ty.named_child(u32::try_from(last).ok()?)?, source)
        }
        _ => None,
    }
}
