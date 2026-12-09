//! The names a JavaScript or TypeScript binding target declares: a plain
//! identifier, or every name a destructuring pattern binds, nested too -
//! `const { a, b: c, d = 1, ...rest } = x` binds `a`, `c`, `d` and `rest`,
//! `const [e, [f]] = y` binds `e` and `f`. A key renamed (`b` above) and
//! a default value bind nothing.

use super::nodes::named_children;
use tree_sitter::Node;

/// The identifiers `target` binds, in the order written.
pub(super) fn bound_names(target: Node) -> Vec<Node> {
    let mut names = Vec::new();
    collect(target, &mut names);
    names
}

fn collect<'tree>(node: Node<'tree>, names: &mut Vec<Node<'tree>>) {
    match node.kind() {
        "identifier" | "shorthand_property_identifier_pattern" => names.push(node),
        "pair_pattern" => field(node, "value", names),
        "object_assignment_pattern" | "assignment_pattern" => field(node, "left", names),
        "object_pattern" | "array_pattern" | "rest_pattern" => {
            named_children(node).for_each(|child| collect(child, names));
        }
        _ => {}
    }
}

fn field<'tree>(node: Node<'tree>, name: &str, names: &mut Vec<Node<'tree>>) {
    if let Some(child) = node.child_by_field_name(name) {
        collect(child, names);
    }
}
