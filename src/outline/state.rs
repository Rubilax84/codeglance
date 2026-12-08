//! What a TypeScript class keeps: its fields, and apart from them the
//! dependencies it has injected, so that a review weighs each against a
//! limit of its own. Every member is counted once, as one or the other.

use super::Symbol;
use super::nodes::{named_children, text};
use super::syntax::CONSTRUCTOR;
use tree_sitter::Node;

/// The function Angular injects a dependency with: `store = inject(Store)`.
const INJECT: &str = "inject";

/// Sets the `fields` and `deps` of `symbol`, the class `class` declares.
pub(super) fn count(symbol: &mut Symbol, class: Node, source: &[u8]) {
    let kept = of(class, source);
    symbol.fields = kept.fields;
    symbol.deps = kept.deps;
}

#[derive(Default)]
struct State {
    fields: usize,
    deps: usize,
}

/// A dependency is a field set by `inject(...)`, or a constructor
/// parameter, a property or not, typed with a class (a named type
/// starting with an uppercase letter). A field is any other declared
/// field, or a parameter property that is not a dependency.
fn of(class: Node, source: &[u8]) -> State {
    let mut state = State::default();
    let Some(body) = class.child_by_field_name("body") else {
        return state;
    };
    for member in named_children(body) {
        match member.kind() {
            "public_field_definition" if is_injected(member, source) => state.deps += 1,
            "public_field_definition" => state.fields += 1,
            "method_definition" if is_constructor(member, source) => {
                for parameter in parameters(member) {
                    if is_typed_with_a_class(parameter, source) {
                        state.deps += 1;
                    } else if is_property(parameter) {
                        state.fields += 1;
                    }
                }
            }
            _ => {}
        }
    }
    state
}

/// `store = inject(Store)`, `api = inject<Api>(API)`: a call is the one
/// node with a `function`, and `this.inject` is not `inject`.
fn is_injected(field: Node, source: &[u8]) -> bool {
    field
        .child_by_field_name("value")
        .and_then(|call| call.child_by_field_name("function"))
        .is_some_and(|function| text(function, source) == INJECT)
}

fn is_constructor(method: Node, source: &[u8]) -> bool {
    method
        .child_by_field_name("name")
        .is_some_and(|name| text(name, source) == CONSTRUCTOR)
}

fn parameters(constructor: Node) -> impl Iterator<Item = Node> {
    constructor
        .child_by_field_name("parameters")
        .into_iter()
        .flat_map(named_children)
}

/// `api: Api`, `private repo: Repository<User>`, `cfg: config.Options`;
/// not `name: string`, `x = 1` or `a: A | null`.
fn is_typed_with_a_class(parameter: Node, source: &[u8]) -> bool {
    parameter
        .child_by_field_name("type")
        .and_then(|annotation| annotation.named_child(0))
        .and_then(type_name)
        .is_some_and(|name| text(name, source).starts_with(|c: char| c.is_uppercase()))
}

/// The identifier a named type is called by: `Repository` of
/// `Repository<User>`, `Options` of `config.Options`.
fn type_name(node: Node) -> Option<Node> {
    match node.kind() {
        "type_identifier" => Some(node),
        "generic_type" | "nested_type_identifier" => {
            node.child_by_field_name("name").and_then(type_name)
        }
        _ => None,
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
