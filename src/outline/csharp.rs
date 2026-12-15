//! C#, read with a grammar loaded at run time (`grammar add csharp`):
//! namespaces (block and file-scoped) holding their types; classes,
//! structs, interfaces, enums, records (a class, or a struct for `record
//! struct`) and delegates (a type), with the types nested in them, their
//! constructors, methods and properties (as methods), and `const` or
//! `static readonly` fields as constants. `public` is shown as `export` (a
//! member of an interface is public unless it says `private`), attributes
//! as the decorator. Other fields are counted in `fields`; a constructor's
//! (or primary constructor's) parameters typed with a class, and fields
//! marked `[Inject]`, in `deps`.

use super::loaded::GrammarOutliner;
use super::nodes::{joined, named_children, node_symbol, parse, text};
use super::{Parsed, Symbol, SymbolKind};
use crate::nesting::Depth;
use anyhow::Result;
use tree_sitter::{Language, Node};

const LANGUAGE: &str = "csharp";
/// A field with one of these is injected: a dependency, not state.
const INJECTION_ATTRIBUTES: &[&str] = &["Inject"];
/// Constructor parameters typed with these are values, not dependencies
/// (`int`, `string` and the other keywords are never counted).
const VALUE_TYPES: &[&str] = &[
    "String",
    "Object",
    "Guid",
    "DateTime",
    "DateTimeOffset",
    "TimeSpan",
    "Decimal",
    "CancellationToken",
    "List",
    "IList",
    "IEnumerable",
    "ICollection",
    "IReadOnlyList",
    "IReadOnlyCollection",
    "Dictionary",
    "IDictionary",
    "IReadOnlyDictionary",
    "HashSet",
    "ISet",
];

pub struct CSharp;

impl GrammarOutliner for CSharp {
    fn language(&self) -> &'static str {
        LANGUAGE
    }
    fn read(&self, grammar: &Language, source: &str) -> Result<Parsed> {
        let tree = parse(grammar, source)?;
        let walker = Walker {
            source: source.as_bytes(),
        };
        Ok(Parsed::of(
            &tree,
            source,
            walker.compilation_unit(tree.root_node()),
        ))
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
    /// The top level; a file-scoped namespace holds every type after it.
    fn compilation_unit(&self, root: Node) -> Vec<Symbol> {
        let mut out: Vec<Symbol> = Vec::new();
        let mut scoped: Option<Symbol> = None;
        for node in named_children(root) {
            if node.kind() == "file_scoped_namespace_declaration" {
                out.extend(scoped.take());
                scoped = self.namespace(node);
                continue;
            }
            let Some(symbol) = self.declaration(node, Depth::top()) else {
                continue;
            };
            match scoped.as_mut() {
                Some(namespace) => {
                    namespace.end_line = namespace.end_line.max(symbol.end_line);
                    namespace.children.push(symbol);
                }
                None => out.push(symbol),
            }
        }
        out.extend(scoped);
        out
    }

    /// A namespace or a type, in a namespace or at the top level.
    fn declaration(&self, node: Node, depth: Depth) -> Option<Symbol> {
        if node.kind() != "namespace_declaration" {
            return self.type_declaration(node, false, depth);
        }
        let mut namespace = self.namespace(node)?;
        if let (Some(body), Some(deeper)) = (node.child_by_field_name("body"), depth.deeper()) {
            namespace.children = named_children(body)
                .filter_map(|member| self.declaration(member, deeper))
                .collect();
        }
        Some(namespace)
    }

    fn namespace(&self, node: Node) -> Option<Symbol> {
        let name = node.child_by_field_name("name")?;
        Some(node_symbol(
            SymbolKind::Module,
            text(name, self.source),
            node,
            false,
        ))
    }

    fn type_declaration(&self, node: Node, in_interface: bool, depth: Depth) -> Option<Symbol> {
        let (kind, is_interface) = match node.kind() {
            "class_declaration" => (SymbolKind::Class, false),
            "struct_declaration" => (SymbolKind::Struct, false),
            "record_declaration" if has_token(node, "struct") => (SymbolKind::Struct, false),
            "record_declaration" => (SymbolKind::Class, false),
            "enum_declaration" => (SymbolKind::Enum, false),
            "interface_declaration" => (SymbolKind::Interface, true),
            "delegate_declaration" => (SymbolKind::Type, false),
            _ => return None,
        };
        let name = node.child_by_field_name("name")?;
        let mut symbol = self.symbol(kind, node, name, in_interface);
        let mut kept = Kept::default();
        if kind != SymbolKind::Type
            && let Some(body) = node.child_by_field_name("body")
        {
            kept = self.members(body, is_interface, &mut symbol.children, depth);
        }
        if let Some(primary) = named_children(node).find(|n| n.kind() == "parameter_list") {
            match node.kind() {
                "record_declaration" => kept.fields += named_children(primary).count(),
                "delegate_declaration" => {}
                _ => kept.constructed = kept.constructed.max(self.dependencies(primary)),
            }
        }
        symbol.fields = kept.fields;
        symbol.deps = kept.injected + kept.constructed;
        Some(symbol)
    }

    /// The members of a type at `depth`; a type nested in it past
    /// `MOST_NESTED` is left out.
    fn members(&self, body: Node, in_interface: bool, out: &mut Vec<Symbol>, depth: Depth) -> Kept {
        let mut kept = Kept::default();
        for member in named_children(body) {
            match member.kind() {
                "method_declaration" | "property_declaration" => {
                    out.extend(self.named(SymbolKind::Method, member, in_interface));
                }
                "constructor_declaration" => {
                    out.extend(self.named(SymbolKind::Constructor, member, in_interface));
                    let parameters = member.child_by_field_name("parameters");
                    let deps = parameters.map_or(0, |list| self.dependencies(list));
                    kept.constructed = kept.constructed.max(deps);
                }
                "field_declaration" => self.fields(member, in_interface, out, &mut kept),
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

    /// A `const` or `static readonly` field is a constant per name it
    /// declares; any other is counted once per name.
    fn fields(&self, node: Node, in_interface: bool, out: &mut Vec<Symbol>, kept: &mut Kept) {
        let constant = self.has_modifier(node, "const")
            || (self.has_modifier(node, "static") && self.has_modifier(node, "readonly"));
        let names: Vec<Node> = named_children(node)
            .filter(|n| n.kind() == "variable_declaration")
            .flat_map(named_children)
            .filter(|n| n.kind() == "variable_declarator")
            .filter_map(|declarator| declarator.child_by_field_name("name"))
            .collect();
        if constant {
            out.extend(
                names
                    .into_iter()
                    .map(|name| self.symbol(SymbolKind::Const, node, name, in_interface)),
            );
        } else if self.is_injected(node) {
            kept.injected += names.len();
        } else {
            kept.fields += names.len();
        }
    }

    fn symbol(&self, kind: SymbolKind, node: Node, name: Node, in_interface: bool) -> Symbol {
        let public = self.has_modifier(node, "public")
            || (in_interface && !self.has_modifier(node, "private"));
        let mut symbol = node_symbol(kind, text(name, self.source), node, public);
        let name_line = name.start_position().row + 1;
        symbol.name_line = Some(name_line).filter(|line| *line != symbol.start_line);
        symbol.decorator = joined(
            self.attributes(node)
                .into_iter()
                .map(|name| format!("[{name}]"))
                .collect(),
        );
        symbol
    }

    /// The names of the attributes on `node`: `Route` of `[Route("x")]`.
    fn attributes(&self, node: Node) -> Vec<&str> {
        named_children(node)
            .filter(|n| n.kind() == "attribute_list")
            .flat_map(named_children)
            .filter(|n| n.kind() == "attribute")
            .filter_map(|n| n.child_by_field_name("name"))
            .map(|name| text(name, self.source))
            .collect()
    }

    fn has_modifier(&self, node: Node, word: &str) -> bool {
        named_children(node).any(|n| n.kind() == "modifier" && text(n, self.source) == word)
    }

    fn is_injected(&self, node: Node) -> bool {
        self.attributes(node)
            .iter()
            .any(|a| INJECTION_ATTRIBUTES.contains(a))
    }

    /// The parameters typed with a class: `IRepo repo`, `ILogger<T> log`,
    /// `Shop.Clock clock`, `IRepo? repo`; not `int n`, `string s` or
    /// `List<Item> items`.
    fn dependencies(&self, parameters: Node) -> usize {
        named_children(parameters)
            .filter(|p| p.kind() == "parameter")
            .filter_map(|p| p.child_by_field_name("type"))
            .filter_map(|ty| class_name(ty, self.source))
            .filter(|name| !VALUE_TYPES.contains(name))
            .count()
    }
}

/// Whether `node` has the keyword `token` among its own children.
fn has_token(node: Node, token: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .any(|child| child.kind() == token)
}

/// `Repo` of `Repo`, `Cache<User>`, `Shop.Repo` and `Repo?`; none for a
/// keyword type, an array or a tuple.
fn class_name<'s>(ty: Node, source: &'s [u8]) -> Option<&'s str> {
    match ty.kind() {
        "identifier" => Some(text(ty, source)),
        "generic_name" => class_name(ty.named_child(0)?, source),
        "qualified_name" | "alias_qualified_name" => {
            class_name(ty.child_by_field_name("name")?, source)
        }
        "nullable_type" => class_name(ty.child_by_field_name("type")?, source),
        _ => None,
    }
}
