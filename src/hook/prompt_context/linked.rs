//! One optional same-file helper, with no repository-wide traversal.
//! A bare call and a unique top-level declaration are evidence by name,
//! not a guarantee of runtime dispatch.
use crate::outline::Outliners;
use crate::regions;
use crate::search::Hit;
use crate::shown;
use std::collections::{HashMap, HashSet};
use tree_sitter::{Node, Parser};

const MAX_BYTES: usize = 128 * 1024;

fn function(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "function_item" | "function_definition" | "function_declaration"
    )
}

pub(super) fn helper(hit: &Hit, bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let language = Outliners::code().grammar(&hit.path)?;
    let text = std::str::from_utf8(bytes).ok()?;
    let mut parser = Parser::new();
    parser.set_language(&language).ok()?;
    let tree = parser.parse(bytes, None)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    let mut declarations = HashMap::new();
    let mut cursor = root.walk();
    for mut node in root.named_children(&mut cursor) {
        if node.kind() == "export_statement" {
            let Some(decl) = node.child_by_field_name("declaration") else {
                continue;
            };
            node = decl;
        }
        if function(node) {
            let name = node.child_by_field_name("name")?.utf8_text(bytes).ok()?;
            declarations
                .entry(name)
                .and_modify(|item| *item = None)
                .or_insert(Some(node));
        }
    }
    let caller = declarations.remove(hit.span.name.as_str())??;
    if caller.start_position().row + 1 < hit.span.start_line
        || caller.end_position().row + 1 != hit.span.end_line
    {
        return None;
    }
    let body = caller.child_by_field_name("body")?;
    let regions = regions::from_tree(root, text);
    let bound: HashSet<_> = regions
        .bound(text)
        .filter(|(at, _)| caller.byte_range().contains(at))
        .map(|(_, name)| name)
        .collect();
    let mut stack = vec![body];
    let mut found = None;
    while let Some(node) = stack.pop() {
        if function(node)
            || matches!(
                node.kind(),
                "arrow_function" | "lambda" | "closure_expression" | "function_expression"
            )
        {
            continue;
        }
        if matches!(node.kind(), "call_expression" | "call")
            && let Some(target) = node.child_by_field_name("function")
            && target.kind() == "identifier"
        {
            let name = target.utf8_text(bytes).ok()?;
            if let Some(Some(decl)) = declarations.get(name)
                && !bound.contains(name)
                && shown::is_plain(name)
            {
                if found.is_some_and(|(other, _)| other != name) {
                    return None;
                }
                found = Some((name, *decl));
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    let (name, decl) = found?;
    Some(format!(
        "\n{}:{}-{}  {}",
        hit.path,
        decl.start_position().row + 1,
        decl.end_position().row + 1,
        name
    ))
}

#[cfg(test)]
mod tests {
    use super::super::{MAX_OUTPUT, linked_locations, locations};
    use super::*;
    use crate::chunk::Span;

    fn hit(path: &str, score: f32) -> Hit {
        Hit {
            path: path.into(),
            score,
            span: Span {
                name: "save".into(),
                kind: "function".into(),
                start_line: 1,
                end_line: 1,
            },
        }
    }

    #[test]
    fn one_hop_preserves_existing_locations_and_stops_before_the_next_call() {
        for (path, source) in [
            (
                "order.ts",
                "export function save() { write(); write(); }\nfunction write() { next(); }\nfunction next() {}",
            ),
            (
                "order.py",
                "def save(): write()\ndef write(): next()\ndef next(): pass",
            ),
            (
                "order.rs",
                "fn save() { write(); }\nfn write() { next(); }\nfn next() {}",
            ),
        ] {
            let hits = [hit(path, 5.0), hit("other.rs", 4.2)];
            let old = locations(&hits).unwrap();
            let text = linked_locations(&hits, |p| {
                assert_eq!(p, path);
                Some(source.as_bytes().to_vec())
            })
            .unwrap();
            assert_eq!(text, format!("{old}\n{path}:2-2  write"));
            assert!(text.len() <= MAX_OUTPUT);
        }
    }

    #[test]
    fn weak_ambiguous_or_full_results_never_read_source() {
        for hits in [
            vec![hit("a.ts", 3.9)],
            vec![hit("a.ts", 5.0), hit("b.ts", 4.8)],
            vec![hit("a.ts", 5.0), hit("b.ts", 4.2), hit("c.ts", 4.0)],
        ] {
            assert_eq!(
                linked_locations(&hits, |_| panic!("unexpected read")),
                locations(&hits)
            );
        }
    }

    #[test]
    fn ignore_prose_members_shadowing_nested_calls_and_ambiguous_targets() {
        for code in [
            "function save() { /* write() */ return 'write()'; }",
            "function save() { obj.write(); }",
            "function save(write: Function) { write(); }",
            "function save() { const f = () => write(); }",
            "function save() { write(); other(); }",
            "function save() { write(); } function write() {}",
            "function save() { save(); }",
        ] {
            let source = format!("{code}\nfunction write() {{}}\nfunction other() {{}}");
            assert_eq!(helper(&hit("a.ts", 5.0), source.as_bytes()), None, "{code}");
        }
    }
}
