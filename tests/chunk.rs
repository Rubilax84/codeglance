use codeglance::chunk::{Chunk, FILE_KIND, MAX_CHUNK_BYTES, Span, chunks};
use codeglance::outline::{LARGE, Outline, Outliners, Symbol, SymbolKind};

fn outline(path: &str, source: &str) -> Outline {
    let outliners = Outliners::standard();
    let outliner = outliners.for_path(path).unwrap();
    Outline {
        parsed_as: outliner.language().to_owned(),
        lines: source.lines().count(),
        symbols: outliner.outline(source).unwrap(),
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
fn a_class_is_its_header_and_one_chunk_per_method_with_the_class_line() {
    let got = cut("src/orders.service.ts", SERVICE);
    let spans: Vec<&Span> = got.iter().map(|chunk| &chunk.span).collect();
    assert_eq!(
        spans,
        [
            &span(1, 4, "class", "OrdersService"),
            &span(5, 7, "method", "OrdersService.load"),
            &span(9, 11, "method", "OrdersService.save"),
        ]
    );
    assert_eq!(
        got[0].text,
        "@Injectable()\nexport class OrdersService {\n  private readonly api = inject(Api);\n"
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
        children: Vec::new(),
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
