//! The names a file gives rather than uses: an object's or a class's
//! member names (`{ DE: 'Germany' }`, `send() {}`, `f(name=1)`), and the
//! local bindings it declares (`const held = ...`, a parameter, a `let`).
//! A key names a member, never a symbol in scope; a binding is the file's
//! own symbol of that name.

use crate::nesting::{Depth, MOST_SYNTAX_NESTED};
use std::ops::Range;
use tree_sitter::Node;

/// A node kind and the field of it that holds a member's name.
const KEYS: &[(&str, &str)] = &[
    ("pair", "key"),
    ("pair_pattern", "key"),
    ("public_field_definition", "name"),
    ("field_definition", "property"),
    ("method_definition", "name"),
    ("property_signature", "name"),
    ("method_signature", "name"),
    ("abstract_method_signature", "name"),
    ("keyword_argument", "name"),
    ("field_initializer", "field"),
    ("field_declaration", "name"),
];
/// A node kind and the field of it that holds what it binds.
const BINDINGS: &[(&str, &str)] = &[
    ("variable_declarator", "name"),
    ("required_parameter", "pattern"),
    ("optional_parameter", "pattern"),
    ("arrow_function", "parameter"),
    ("catch_clause", "parameter"),
    ("let_declaration", "pattern"),
    ("parameter", "pattern"),
    ("short_var_declaration", "left"),
    ("parameter_declaration", "name"),
    ("default_parameter", "name"),
    ("typed_default_parameter", "name"),
    ("assignment", "left"),
    ("for_in_statement", "left"),
    ("for_statement", "left"),
    ("for_in_clause", "left"),
    ("for_expression", "pattern"),
    ("range_clause", "left"),
];
/// Rust's refutable patterns, `if let [first, rest @ ..] = v` and a match
/// arm's: a name in them is a binding only when spelled as one, in lower
/// case, as `None` and `MAX` name a variant and a constant there.
const REFUTABLE: &[(&str, &str)] = &[("let_condition", "pattern"), ("match_arm", "pattern")];
/// Kinds whose children are each a parameter, a name or a pattern.
const PARAMETER_LISTS: &[&str] = &[
    "formal_parameters",
    "parameters",
    "closure_parameters",
    "typed_parameter",
];
/// Kinds a pattern binds through: the names inside are bound.
const PATTERNS: &[&str] = &[
    "object_pattern",
    "array_pattern",
    "assignment_pattern",
    "object_assignment_pattern",
    "shorthand_property_identifier_pattern",
    "pair_pattern",
    "rest_pattern",
    "tuple_pattern",
    "pattern_list",
    "list_pattern",
    "tuple_struct_pattern",
    "struct_pattern",
    "field_pattern",
    "slice_pattern",
    "ref_pattern",
    "mut_pattern",
    "reference_pattern",
    "identifier_pattern",
    "or_pattern",
    "captured_pattern",
    "match_pattern",
    "expression_list",
];
/// Fields inside a pattern that name a type or a member, not a binding.
const NOT_BOUND_FIELDS: &[&str] = &["type", "key", "right", "condition"];
/// The identifier kinds a binding is spelled with.
const BOUND_KINDS: &[&str] = &["identifier", "shorthand_property_identifier_pattern"];

/// The range of the member name `node` gives, if it gives one.
pub fn key(node: Node) -> Option<Range<usize>> {
    let (_, field) = KEYS.iter().find(|(kind, _)| *kind == node.kind())?;
    let name = node.child_by_field_name(field)?;
    name.kind()
        .ends_with("identifier")
        .then(|| name.byte_range())
}

/// The ranges of the names `node` of `source` binds, added to `into`.
pub fn bindings(node: Node, source: &[u8], into: &mut Vec<Range<usize>>) {
    let kind = node.kind();
    if let Some((_, field)) = BINDINGS.iter().find(|(k, _)| *k == kind)
        && let Some(target) = node.child_by_field_name(field)
    {
        bound(target, into, Depth::within(MOST_SYNTAX_NESTED));
    }
    if let Some((_, field)) = REFUTABLE.iter().find(|(k, _)| *k == kind)
        && let Some(target) = node.child_by_field_name(field)
    {
        let mut names = Vec::new();
        bound(target, &mut names, Depth::within(MOST_SYNTAX_NESTED));
        let lower = |name: &Range<usize>| !source[name.start].is_ascii_uppercase();
        into.extend(names.into_iter().filter(lower));
    }
    if PARAMETER_LISTS.contains(&kind) {
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        for child in children
            .into_iter()
            .filter(|c| BOUND_KINDS.contains(&c.kind()))
        {
            into.push(child.byte_range());
        }
    }
}

/// `target` itself when it is a name, or each name its pattern binds, down
/// to the limit of `depth`.
fn bound(target: Node, into: &mut Vec<Range<usize>>, depth: Depth) {
    if BOUND_KINDS.contains(&target.kind()) {
        into.push(target.byte_range());
        return;
    }
    let Some(deeper) = depth.deeper() else {
        return;
    };
    if !PATTERNS.contains(&target.kind()) {
        return;
    }
    let mut cursor = target.walk();
    let children: Vec<Node> = target.named_children(&mut cursor).collect();
    for (at, child) in children.into_iter().enumerate() {
        let field = target.field_name_for_named_child(at as u32);
        if !field.is_some_and(|f| NOT_BOUND_FIELDS.contains(&f)) {
            bound(child, into, deeper);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::outline::Outliners;
    use crate::regions::read;

    /// The text of each key and each binding of `source`, read as `path`.
    fn names(path: &str, source: &str) -> (Vec<String>, Vec<String>) {
        let regions = read(&Outliners::code().grammar(path).unwrap(), source);
        let texts = |ranges: &[std::ops::Range<usize>]| -> Vec<String> {
            let mut texts: Vec<String> = ranges.iter().map(|r| source[r.clone()].into()).collect();
            texts.sort();
            texts
        };
        (texts(&regions.keys), texts(&regions.bindings))
    }

    #[test]
    fn typescript_keys_are_members_named_and_bindings_are_locals_declared() {
        let (keys, bound) = names(
            "a.ts",
            "const words = { DE: 'x', [k]: 1, ES };\nclass C { held = 1; send(a: Cart, b = PT) {} }\n\
             interface I { quiet: string; stop(): void }\nfunction f({ ended, DE: de, on = PT }, ...rest) {\n  \
             for (const [held, ms] of x) {}\n  const g = (y) => y;\n  try {} catch (e) {}\n  return PT;\n}\n",
        );
        assert_eq!(keys, ["DE", "DE", "held", "quiet", "send", "stop"]);
        assert_eq!(
            bound,
            [
                "a", "b", "de", "e", "ended", "g", "held", "ms", "on", "rest", "words", "y"
            ],
            "never a key, a type, a default's value or a computed key"
        );
    }

    #[test]
    fn rust_and_python_bindings_and_keys() {
        let (keys, bound) = names(
            "a.rs",
            "struct S { a: u32 }\nfn f(x: Cart, (p, q): (u8, u8)) {\n    let Some(y) = z else { return };\n    \
             let s = S { a: 1 };\n    for (i, j) in w {}\n    let c = |k| k;\n}\n",
        );
        assert_eq!(keys, ["a", "a"]);
        assert_eq!(bound, ["c", "i", "j", "k", "p", "q", "s", "x", "y"]);
        let (_, bound) = names(
            "a.rs",
            "fn f(v: &[u8]) {\n    if let [first, rest @ ..] = v {}\n    while let Some(n) = it.next() {}\n    \
             match v { [only] => {}, [x, .., ref y] if ready => {}, None | Some(EMPTY) => {}, z => {} }\n}\n",
        );
        assert_eq!(
            bound,
            ["first", "n", "only", "rest", "v", "x", "y", "z"],
            "never a guard, a variant or a constant"
        );
        let (_, bound) = names(
            "a.rs",
            "fn f(v: &[u8]) {\n    let [a, b] = pair;\n    let [head, tail @ ..] = v else { return };\n    \
             let [.., ref last, mut end] = v;\n}\n",
        );
        assert_eq!(bound, ["a", "b", "end", "head", "last", "tail", "v"]);
        let (keys, bound) = names(
            "a.py",
            "name = 1\nobj.attr = 2\ndef f(a, b: int, c=3, *, d: int = 4):\n    \
             for e in x: pass\n    return g(name=1, other=[h for h in y])\n",
        );
        assert_eq!(keys, ["name", "other"]);
        assert_eq!(bound, ["a", "b", "c", "d", "e", "h", "name"]);
    }

    /// A pattern nested far past `MOST_SYNTAX_NESTED` binds its names down
    /// to the limit, never past the stack.
    #[test]
    fn a_pattern_nested_past_the_limit_is_read_down_to_it() {
        let levels = 20_000;
        let source = format!(
            "fn f() {{\n    let (top, {}deep{}) = v;\n}}\n",
            "(".repeat(levels),
            ",)".repeat(levels)
        );
        let (_, bound) = names("a.rs", &source);
        assert!(bound.contains(&"top".to_owned()), "{bound:?}");
        assert!(!bound.contains(&"deep".to_owned()), "past the limit");
    }
}
