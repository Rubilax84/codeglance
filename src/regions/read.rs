//! One walk over a file's syntax tree, in any grammar an outliner reads:
//! the kinds below are the names those grammars give the nodes.

use super::names::{bindings, key};
use super::{Regions, Source};
use crate::nesting::{Depth, MOST_SYNTAX_NESTED};
use tree_sitter::{Language, Node, Parser};

/// Comments in every grammar here have `comment` in their kind.
const COMMENT: &str = "comment";
/// Text that is never code: strings and characters (JavaScript and
/// TypeScript, Rust, Python, Go), a regular expression, JSX text.
const PROSE_KINDS: &[&str] = &[
    "string",
    "template_string",
    "string_literal",
    "raw_string_literal",
    "char_literal",
    "concatenated_string",
    "interpreted_string_literal",
    "rune_literal",
    "regex",
    "jsx_text",
];
/// Code inside a string: `${...}` of a template, `{...}` of an f-string.
const CODE_IN_PROSE: &[&str] = &["template_substitution", "interpolation"];
/// Statements that bring names in: `import` (JavaScript, TypeScript,
/// Python, Go), `from x import`, Rust's `use` and `extern crate`.
const IMPORT_KINDS: &[&str] = &[
    "import_statement",
    "import_from_statement",
    "future_import_statement",
    "import_declaration",
    "use_declaration",
    "extern_crate_declaration",
];
/// `export { a } from './a'`: an export with a source re-exports.
const EXPORT: &str = "export_statement";
/// `mod cart;` declares a module in another file; `mod cart { }` holds code.
const MOD_ITEM: &str = "mod_item";
/// The field naming the module of an import or export, and of a Go spec.
const SOURCE_FIELDS: &[&str] = &["source", "path"];
const CALL: &str = "call_expression";
/// A Rust string literal, and what a macro's arguments are parsed as.
const RUST_STRING: &str = "string_literal";
const MACRO_ARGUMENTS: &str = "token_tree";
/// `import('./x')` and `require('./x')` name a module from inside code.
const LOADERS: &[&str] = &["import", "require"];

/// The regions of `source` read with `grammar`; a file that does not parse
/// at all has none, and every name in it counts as code.
pub fn read(grammar: &Language, source: &str) -> Regions {
    let mut parser = Parser::new();
    let tree = match parser.set_language(grammar) {
        Ok(()) => parser.parse(source, None),
        Err(_) => None,
    };
    tree.map_or_else(Regions::default, |tree| from_tree(tree.root_node(), source))
}

/// Reuse a syntax tree already parsed from this exact source.
pub(crate) fn from_tree(root: Node<'_>, source: &str) -> Regions {
    let mut walker = Walker {
        source: source.as_bytes(),
        regions: Regions::default(),
    };
    walker.node(root, Depth::within(MOST_SYNTAX_NESTED));
    walker.regions
}

struct Walker<'a> {
    source: &'a [u8],
    regions: Regions,
}

impl Walker<'_> {
    /// `node` at `depth`; what is nested past the limit is left unread.
    fn node(&mut self, node: Node, depth: Depth) {
        let Some(deeper) = depth.deeper() else {
            return;
        };
        let kind = node.kind();
        if kind.contains(COMMENT) {
            self.regions.prose.push(node.byte_range());
            return;
        }
        if PROSE_KINDS.contains(&kind) {
            let mut from = node.start_byte();
            self.prose(node, &mut from, deeper);
            if is_format_string(node) {
                for name in captured(self.text(node)) {
                    let start = node.start_byte() + name.start;
                    self.push_prose(from, start);
                    from = node.start_byte() + name.end;
                }
            }
            self.push_prose(from, node.end_byte());
            return;
        }
        if is_import(node) {
            self.regions.imports.push(node.byte_range());
            self.sources_of(node, kind == EXPORT);
        } else if kind == CALL {
            self.loaded(node);
        }
        self.regions.keys.extend(key(node));
        bindings(node, self.source, &mut self.regions.bindings);
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        for child in children {
            self.node(child, deeper);
        }
    }

    /// The text of a string from `from` on, cut around the code inside it,
    /// which is walked as code.
    fn prose(&mut self, node: Node, from: &mut usize, depth: Depth) {
        let Some(deeper) = depth.deeper() else {
            return;
        };
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        for child in children {
            if CODE_IN_PROSE.contains(&child.kind()) {
                self.push_prose(*from, child.start_byte());
                self.node(child, deeper);
                *from = child.end_byte();
            } else if child.child_count() > 0 {
                self.prose(child, from, deeper);
            }
        }
    }

    fn push_prose(&mut self, start: usize, end: usize) {
        if start < end {
            self.regions.prose.push(start..end);
        }
    }

    /// The module an import or an export names in a string, if it does; a
    /// Go import lists one spec a module.
    fn sources_of(&mut self, node: Node, reexport: bool) {
        for field in SOURCE_FIELDS {
            if let Some(source) = node.child_by_field_name(field) {
                self.source(source, reexport);
            }
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        for child in children {
            if child.kind().starts_with("import_spec") {
                self.sources_of(child, reexport);
            }
        }
    }

    /// `import('./x')` or `require('./x')`.
    fn loaded(&mut self, call: Node) {
        let Some(function) = call.child_by_field_name("function") else {
            return;
        };
        if !LOADERS.contains(&self.text(function)) {
            return;
        }
        let first = call
            .child_by_field_name("arguments")
            .and_then(|arguments| arguments.named_child(0));
        if let Some(first) = first {
            self.source(first, false);
        }
    }

    fn source(&mut self, node: Node, reexport: bool) {
        if !PROSE_KINDS.contains(&node.kind()) {
            return;
        }
        let quoted = self.text(node);
        let spec = quoted.trim_matches(|c| matches!(c, '\'' | '"' | '`'));
        if !spec.is_empty() {
            self.regions.sources.push(Source {
                spec: spec.to_owned(),
                reexport,
            });
        }
    }

    fn text(&self, node: Node) -> &str {
        node.utf8_text(self.source).unwrap_or("")
    }
}

/// A Rust string handed to a macro, which may capture names:
/// `format!("{total}")`.
fn is_format_string(node: Node) -> bool {
    node.kind() == RUST_STRING && node.parent().is_some_and(|p| p.kind() == MACRO_ARGUMENTS)
}

/// The names a format string captures, `total` of `{total}` or `{total:>4}`,
/// as ranges of `text`; `{{` is a brace, `{0}` a position.
fn captured(text: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = text.as_bytes();
    let mut names = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'{' {
            at += 1;
            continue;
        }
        if bytes.get(at + 1) == Some(&b'{') {
            at += 2;
            continue;
        }
        let start = at + 1;
        let end = start
            + bytes[start..]
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                .count();
        let closed = matches!(bytes.get(end), Some(b'}' | b':'));
        if closed && end > start && !bytes[start].is_ascii_digit() {
            names.push(start..end);
        }
        at = end.max(start);
    }
    names
}

fn is_import(node: Node) -> bool {
    match node.kind() {
        EXPORT => node.child_by_field_name("source").is_some(),
        MOD_ITEM => node.child_by_field_name("body").is_none(),
        kind => IMPORT_KINDS.contains(&kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::Outliners;

    /// The text of each prose and import region of `source`, as `path`'s
    /// grammar reads it, and the sources.
    fn regions(path: &str, source: &str) -> (Vec<String>, Vec<String>, Vec<(String, bool)>) {
        let grammar = Outliners::code().grammar(path).unwrap();
        let read = read(&grammar, source);
        let texts = |ranges: &[std::ops::Range<usize>]| {
            ranges
                .iter()
                .map(|r| source[r.clone()].to_owned())
                .collect()
        };
        let sources = read
            .sources
            .iter()
            .map(|s| (s.spec.clone(), s.reexport))
            .collect();
        (texts(&read.prose), texts(&read.imports), sources)
    }

    fn pairs(list: &[(&str, bool)]) -> Vec<(String, bool)> {
        list.iter().map(|(s, r)| (s.to_string(), *r)).collect()
    }

    #[test]
    fn typescript_prose_is_comments_strings_template_text_regexes_and_jsx_text() {
        let (prose, imports, sources) = regions(
            "a.tsx",
            "import { A } from './a';\nexport * from \"./b\";\n// one\nconst s = `x ${f('y')} z`;\nconst r = /PT/;\nconst j = <b>PT</b>;\nrequire('./c');\nimport('./d');\n",
        );
        assert_eq!(
            prose,
            [
                "'./a'", "\"./b\"", "// one", "`x ", "'y'", " z`", "/PT/", "PT", "'./c'", "'./d'"
            ]
        );
        assert_eq!(
            imports,
            ["import { A } from './a';", "export * from \"./b\";"]
        );
        assert_eq!(
            sources,
            pairs(&[
                ("./a", false),
                ("./b", true),
                ("./c", false),
                ("./d", false)
            ])
        );
    }

    #[test]
    fn rust_imports_are_use_extern_crate_and_a_module_declared_elsewhere() {
        let (prose, imports, _) = regions(
            "a.rs",
            "use crate::cart::Cart;\nextern crate core;\nmod till;\nmod inline {\n    fn f() {}\n}\n/// doc\nfn g() { let _ = \"s\"; let _ = 'c'; let _ = r#\"raw\"#; }\n",
        );
        assert_eq!(
            imports,
            ["use crate::cart::Cart;", "extern crate core;", "mod till;"]
        );
        assert_eq!(prose, ["/// doc\n", "\"s\"", "'c'", "r#\"raw\"#"]);
    }

    #[test]
    fn a_name_a_rust_format_string_captures_is_code() {
        let (prose, _, _) = regions(
            "a.rs",
            "fn f() {\n    format!(\"{a} {{b}} {0} {c:>4}!\", x);\n    let _ = \"{d}\";\n}\n",
        );
        assert_eq!(prose, ["\"{", "} {{b}} {0} {", ":>4}!\"", "\"{d}\""]);
    }

    #[test]
    fn python_f_strings_keep_their_code_and_imports_name_modules() {
        let (prose, imports, _) = regions(
            "a.py",
            "from shop.cart import Cart\nimport os\n\"\"\"doc\"\"\"\nx = f\"a {Cart()} b\"  # note\n",
        );
        assert_eq!(imports, ["from shop.cart import Cart", "import os"]);
        assert_eq!(prose, ["\"\"\"doc\"\"\"", "f\"a ", " b\"", "# note"]);
    }

    #[test]
    fn go_imports_name_their_packages() {
        let (_, imports, sources) = regions(
            "a.go",
            "package main\n\nimport (\n\t\"fmt\"\n\tshop \"example.com/x/shop\"\n)\n\nimport \"os\"\n",
        );
        assert_eq!(imports.len(), 2);
        assert_eq!(
            sources,
            pairs(&[("fmt", false), ("example.com/x/shop", false), ("os", false)])
        );
    }

    #[test]
    fn a_position_is_prose_or_an_import_by_the_ranges_it_falls_in() {
        let regions = Regions {
            prose: vec![2..4, 8..9],
            imports: vec![0..1, 5..6],
            ..Regions::default()
        };
        let prose: Vec<usize> = (0..10).filter(|at| regions.is_prose(*at)).collect();
        assert_eq!(prose, [2, 3, 8]);
        assert!(regions.is_import(0) && !regions.is_import(1));
    }

    /// Far past `MOST_SYNTAX_NESTED`, and deep enough to end a test
    /// thread's stack with no limit.
    const FAR_TOO_DEEP: usize = 20_000;

    /// A tree nested far past the limit is read down to it, never past the
    /// stack: in code, and in code inside a string inside code.
    #[test]
    fn a_tree_nested_past_the_limit_is_read_down_to_it() {
        let deep = |open: &str, inner: &str, close: &str| {
            format!(
                "// kept\nconst x = {}{inner}{};\n",
                open.repeat(FAR_TOO_DEEP),
                close.repeat(FAR_TOO_DEEP)
            )
        };
        for source in [deep("(", "1", ")"), deep("`${", "1", "}`")] {
            let (prose, _, _) = regions("a.ts", &source);
            assert_eq!(prose.first().map(String::as_str), Some("// kept"));
        }
        let shallow = format!("const x = {}'deep'{};", "(".repeat(200), ")".repeat(200));
        let (prose, _, _) = regions("a.ts", &shallow);
        assert_eq!(prose, ["'deep'"], "real nesting is read whole");
    }

    /// A string's own walk stops at the limit too, whoever started it.
    #[test]
    fn a_string_reached_at_the_limit_is_left_unread() {
        let source = "const x = `a${b}`;";
        let grammar = Outliners::code().grammar("a.ts").unwrap();
        let mut parser = Parser::new();
        parser.set_language(&grammar).unwrap();
        let tree = parser.parse(source, None).unwrap();
        let at = source.find('`').unwrap();
        let mut string = tree.root_node().descendant_for_byte_range(at, at).unwrap();
        while string.kind() != "template_string" {
            string = string.parent().unwrap();
        }
        let prose = |depth: Depth| {
            let mut walker = Walker {
                source: source.as_bytes(),
                regions: Regions::default(),
            };
            walker.prose(string, &mut string.start_byte(), depth);
            walker.regions.prose
        };
        let kept: Vec<&str> = prose(Depth::within(MOST_SYNTAX_NESTED))
            .into_iter()
            .map(|range| &source[range])
            .collect();
        assert_eq!(kept, ["`a"]);
        assert!(prose(Depth::within(0)).is_empty());
    }
}
