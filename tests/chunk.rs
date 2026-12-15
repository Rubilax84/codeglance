use codeglance::chunk::{Chunk, FILE_KIND, MAX_CHUNK_BYTES, Span, chunks};
use codeglance::outline::{LARGE, Outline, Outliners, Symbol, SymbolKind};

fn outline(path: &str, source: &str) -> Outline {
    let outliners = Outliners::code();
    let outliner = outliners.for_path(path).unwrap();
    Outline {
        parsed_as: outliner.language().to_owned(),
        lines: source.lines().count(),
        symbols: outliner.outline(source).unwrap(),
        parse_errors: false,
        notes: Vec::new(),
    }
}

fn cut(path: &str, source: &str) -> Vec<Chunk> {
    chunks(path, &outline(path, source), source)
}

fn span(start_line: usize, end_line: usize, kind: &str, name: &str) -> Span {
    Span {
        start_line,
        end_line,
        kind: kind.into(),
        name: name.into(),
    }
}

#[test]
fn a_function_is_one_chunk_of_its_own_lines() {
    let source = "import { x } from './x';\n\nexport function orderTotal(items) {\n  return items.length;\n}\n";
    let got = cut("src/order.ts", source);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].span, span(3, 5, "function", "orderTotal"));
    assert_eq!(
        got[0].text,
        "export function orderTotal(items) {\n  return items.length;\n}"
    );
}

const SERVICE: &str = "@Injectable()
export class OrdersService {
  private readonly api = inject(Api);

  load() {
    return this.api.list();
  }

  save(order) {
    return this.api.save(order);
  }
}
";

#[test]
fn a_class_is_all_its_lines_and_one_chunk_per_method_with_the_class_line() {
    let got = cut("src/orders.service.ts", SERVICE);
    let spans: Vec<&Span> = got.iter().map(|chunk| &chunk.span).collect();
    assert_eq!(
        spans,
        [
            &span(1, 12, "class", "OrdersService"),
            &span(5, 7, "method", "OrdersService.load"),
            &span(9, 11, "method", "OrdersService.save"),
        ]
    );
    assert_eq!(
        got[0].text,
        SERVICE.trim_end(),
        "its methods' words describe the class too, not its header alone"
    );
    assert_eq!(
        got[1].text, "export class OrdersService {\n  load() {\n    return this.api.list();\n  }",
        "the line naming the class, not its decorator, gives the method its context"
    );
}

#[test]
fn a_class_on_one_line_keeps_a_header_of_that_line() {
    let got = cut("a.ts", "class A { m() {} }\n");
    assert_eq!(got[0].span, span(1, 1, "class", "A"));
    assert_eq!(got[1].span, span(1, 1, "method", "A.m"));
    assert_eq!(got[1].text, "class A { m() {} }\nclass A { m() {} }");
}

#[test]
fn a_class_whose_name_is_on_no_header_line_takes_its_first_line_as_context() {
    let source = "@Decorated()\nexport default class {\n  run() {}\n}\n";
    let method = Symbol {
        kind: SymbolKind::Method,
        name: "run".into(),
        exported: false,
        decorator: None,
        start_line: 3,
        end_line: 3,
        name_line: None,
        children: Vec::new(),
        fields: 0,
        deps: 0,
    };
    let class = Symbol {
        kind: SymbolKind::Class,
        name: "Ghost".into(),
        start_line: 1,
        end_line: 4,
        children: vec![method.clone()],
        ..method
    };
    let outline = Outline {
        parsed_as: "typescript".into(),
        lines: 4,
        symbols: vec![class],
        parse_errors: false,
        notes: Vec::new(),
    };
    let got = chunks("a.ts", &outline, source);
    assert_eq!(got[1].text, "@Decorated()\n  run() {}");
}

#[test]
fn a_file_without_symbols_is_one_chunk_named_after_it() {
    let got = cut(
        "apps/shop/src/main.ts",
        "console.log('hi');\nbootstrap();\n",
    );
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].span, span(1, 2, FILE_KIND, "main.ts"));
    assert_eq!(got[0].text, "console.log('hi');\nbootstrap();");
}

#[test]
fn an_empty_or_blank_file_has_no_chunks() {
    assert!(cut("empty.ts", "").is_empty());
    assert!(cut("blank.ts", "\n  \n\n").is_empty());
}

#[test]
fn a_huge_symbol_is_cut_at_a_line_and_keeps_its_whole_range() {
    let body = "  total += 1;\n".repeat(2000);
    let source = format!("export function big() {{\n  let total = 0;\n{body}}}\n");
    let got = cut("big.ts", &source);
    assert_eq!(got[0].span, span(1, 2003, "function", "big"));
    assert!(got[0].text.len() <= MAX_CHUNK_BYTES);
    assert!(got[0].text.len() > MAX_CHUNK_BYTES - 20);
    assert!(got[0].text.ends_with("total += 1;"), "cut at a whole line");
}

#[test]
fn a_huge_single_line_is_cut_at_a_character() {
    // 19 ASCII bytes first, so every two-byte `é` starts at an odd offset
    // and the limit falls inside one.
    let source = format!("export const s = 'x{}';\n", "é".repeat(5000));
    let got = cut("s.ts", &source);
    assert!(got[0].text.len() <= MAX_CHUNK_BYTES);
    assert!(got[0].text.len() >= MAX_CHUNK_BYTES - 1);
    assert!(got[0].text.starts_with("export const s = 'xé"));
}

#[test]
fn a_file_too_large_to_outline_has_no_chunks() {
    let mut big = outline("a.ts", "export function a() {}\n");
    big.parsed_as = LARGE.into();
    assert!(chunks("a.ts", &big, "export function a() {}\n").is_empty());
}

const DOCUMENTED: &str = "import { x } from './x';
/**
 * Locks the account after too many misses.
 */
export function lock() {}

// Counts one more miss.
// Starts over after a lock.
export function miss() {}

// A section heading, not about the next line.

export function plain() {}
export const a = 1; /* trailing */
export function after() {}
";

#[test]
fn the_comment_right_above_a_declaration_is_part_of_its_chunk() {
    let got = cut("src/lock.ts", DOCUMENTED);
    let spans: Vec<&Span> = got.iter().map(|chunk| &chunk.span).collect();
    assert_eq!(
        spans,
        [
            &span(2, 5, "function", "lock"),
            &span(7, 9, "function", "miss"),
            &span(13, 13, "function", "plain"),
            &span(14, 14, "const", "a"),
            &span(15, 15, "function", "after"),
        ],
        "a block, a run of // lines; not across a blank line or into the line of what came before"
    );
    assert!(got[0].text.starts_with("/**\n * Locks the account"));
}

const DOCUMENTED_CLASS: &str = "/** Keeps orders. */
export class Orders {
  private list = [];

  /** Every order, newest first. */
  all() {}

  // Adds one.
  add(order) {}
}
";

#[test]
fn a_method_takes_its_own_comment_and_the_class_its_own() {
    let got = cut("src/orders.ts", DOCUMENTED_CLASS);
    let spans: Vec<&Span> = got.iter().map(|chunk| &chunk.span).collect();
    assert_eq!(
        spans,
        [
            &span(1, 10, "class", "Orders"),
            &span(5, 6, "method", "Orders.all"),
            &span(8, 9, "method", "Orders.add"),
        ]
    );
    assert_eq!(
        got[1].text,
        "export class Orders {\n  /** Every order, newest first. */\n  all() {}"
    );
}

#[test]
fn a_comment_end_without_its_start_above_is_not_taken() {
    let source = "export const a = 1;\nrun();\nrun(); // a*/\nexport function b() {}\n";
    let got = cut("src/b.ts", source);
    assert_eq!(got[1].span, span(4, 4, "function", "b"));
    let top = cut("src/d.ts", "run(); // a*/\nexport function d() {}\n");
    assert_eq!(top[0].span, span(2, 2, "function", "d"));
    let methods = cut(
        "src/m.ts",
        "class M {\n  a() {} /* ends a */\n  b() {}\n}\n",
    );
    assert_eq!(
        methods[2].span,
        span(3, 3, "method", "M.b"),
        "not into the method before"
    );
    let first = cut(
        "src/c.ts",
        "// only a comment above\nexport function c() {}\n",
    );
    assert_eq!(
        first[0].span,
        span(1, 2, "function", "c"),
        "down to the first line"
    );
}

#[test]
fn a_class_without_methods_is_one_chunk_of_its_lines() {
    let got = cut(
        "src/errors.ts",
        "export class Refused extends Error {\n  code = 1;\n}\n",
    );
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].span, span(1, 3, "class", "Refused"));
}

const IMPL: &str = "/// A cart.
pub struct Cart;

/// What a cart does.
impl Cart {
    // Empties it.
    pub fn clear(&mut self) {}

    pub fn total(&self) -> u32 {
        0
    }
}
";

#[test]
fn an_impl_block_is_its_header_and_one_chunk_per_method() {
    let got = cut("src/cart.rs", IMPL);
    let spans: Vec<&Span> = got.iter().map(|chunk| &chunk.span).collect();
    assert_eq!(
        spans,
        [
            &span(1, 2, "struct", "Cart"),
            &span(4, 5, "impl", "Cart"),
            &span(6, 7, "method", "Cart.clear"),
            &span(9, 11, "method", "Cart.total"),
        ],
        "the header stops before the first method's comment; the methods are not repeated in it"
    );
    assert_eq!(got[1].text, "/// What a cart does.\nimpl Cart {");
    assert_eq!(
        got[2].text,
        "impl Cart {\n    // Empties it.\n    pub fn clear(&mut self) {}"
    );
}

#[test]
fn a_module_is_its_header_and_one_chunk_per_member() {
    let source =
        "export namespace Shop {\n  export function open() {}\n  export function close() {}\n}\n";
    let got = cut("src/shop.ts", source);
    let spans: Vec<&Span> = got.iter().map(|chunk| &chunk.span).collect();
    assert_eq!(spans[0], &span(1, 1, "mod", "Shop"));
    assert_eq!(spans.len(), 3, "{spans:?}");
}

const PROXY: &str = "class Proxy:
    def __init__(self, url, auth=None, headers=None):
        self.url = url

    def __repr__(self):
        return f\"Proxy({self.url!r})\"
";

#[test]
fn a_python_class_whose_header_is_one_line_carries_its_methods() {
    let got = cut("httpx/_config.py", PROXY);
    assert_eq!(got[0].span, span(1, 6, "class", "Proxy"));
    assert!(
        got[0].text.contains("url, auth=None, headers=None"),
        "{:?}",
        got[0].text
    );
    assert_eq!(got[1].span, span(2, 3, "method", "Proxy.__init__"));
}

#[test]
fn a_huge_class_is_cut_at_a_line_and_keeps_its_whole_range() {
    let body = "  total = 1;\n".repeat(400);
    let source = format!("export class Big {{\n{body}  run() {{}}\n}}\n");
    let got = cut("big.ts", &source);
    assert_eq!(got[0].span, span(1, 403, "class", "Big"));
    assert!(got[0].text.len() <= MAX_CHUNK_BYTES);
    assert!(got[0].text.ends_with("total = 1;"));
}

#[test]
fn a_container_without_members_is_one_chunk_of_its_lines() {
    let got = cut(
        "src/cart.rs",
        "struct Cart;\n\nimpl Marker for Cart {\n    // nothing to add\n}\n",
    );
    assert_eq!(got[1].span, span(3, 5, "impl", "Marker for Cart"));
}
