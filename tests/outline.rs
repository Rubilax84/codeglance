use codeglance::outline::{JavaScript, Outliner, Outliners, Symbol, Tsx, TypeScript};

/// One line per symbol: `export? @decorator? kind name start-end`, children indented.
fn flat(outliner: &dyn Outliner, source: &str) -> Vec<String> {
    fn walk(symbol: &Symbol, depth: usize, out: &mut Vec<String>) {
        let mut line = "  ".repeat(depth);
        if symbol.exported {
            line.push_str("export ");
        }
        if let Some(decorator) = &symbol.decorator {
            line.push_str(decorator);
            line.push(' ');
        }
        line.push_str(&format!(
            "{} {} {}-{}",
            symbol.kind.label(),
            symbol.name,
            symbol.start_line,
            symbol.end_line
        ));
        out.push(line);
        for child in &symbol.children {
            walk(child, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    for symbol in outliner.outline(source).unwrap() {
        walk(&symbol, 0, &mut out);
    }
    out
}

const SERVICE: &str = r#"import { Injectable } from '@acme/core';

@Injectable({ providedIn: 'root' })
export class OrdersService {
  private readonly cache = new Map();

  constructor(private readonly http: Http) {}

  @Memo()
  load(id: string): Order {
    return this.http.get(id);
  }

  get size(): number {
    return this.cache.size;
  }

  set size(value: number) {}
}
"#;

#[test]
fn a_decorated_class_loses_its_decorator_its_methods_or_the_decorator_lines() {
    assert_eq!(
        flat(&TypeScript, SERVICE),
        [
            "export @Injectable class OrdersService 3-19",
            "  constructor constructor 7-7",
            "  @Memo method load 9-12",
            "  get size 14-16",
            "  set size 18-18",
        ]
    );
}

#[test]
fn class_fields_are_listed_as_symbols_and_drown_the_methods() {
    let symbols = TypeScript.outline(SERVICE).unwrap();
    assert!(symbols[0].children.iter().all(|c| c.name != "cache"));
}

#[test]
fn a_private_function_is_shown_as_exported_or_an_exported_one_is_missed() {
    let source = "export function total(a: number) {\n  return a;\n}\nfunction helper() {}\n";
    assert_eq!(
        flat(&TypeScript, source),
        ["export function total 1-3", "function helper 4-4"]
    );
}

#[test]
fn an_exported_arrow_function_or_top_level_let_is_not_listed() {
    let source = "export const toTotal = (x: number) =>\n  x * 2;\nlet counter = 0;\nconst a = 1, b = 2;\nconst { c } = obj;\n";
    assert_eq!(
        flat(&TypeScript, source),
        [
            "export const toTotal 1-2",
            "let counter 3-3",
            "const a 4-4",
            "const b 4-4",
            "const c 5-5",
        ]
    );
}

/// A variable is labelled by the keyword it is declared with, one or
/// several on a line alike.
#[test]
fn a_variable_is_labelled_let_var_or_const_as_written() {
    let source = "export let v = 1, w = 2;\nexport var x = 3;\nvar y = 4, z = 5;\nexport const c = 6;\nexport let only = 7;\n";
    assert_eq!(
        flat(&TypeScript, source),
        [
            "export let v 1-1",
            "export let w 1-1",
            "export var x 2-2",
            "var y 3-3",
            "var z 3-3",
            "export const c 4-4",
            "export let only 5-5",
        ]
    );
}

#[test]
fn interfaces_type_aliases_and_enums_are_not_outlined() {
    let source = "export interface Order {\n  id: string;\n}\ntype Id = string;\nexport enum Status {\n  Open,\n  Done,\n}\n";
    assert_eq!(
        flat(&TypeScript, source),
        [
            "export interface Order 1-3",
            "type Id 4-4",
            "export enum Status 5-8"
        ]
    );
}

#[test]
fn an_abstract_class_a_declare_and_a_later_export_list_are_missed() {
    let source = "export abstract class Base {\n  abstract run(): void;\n}\ndeclare function ambient(): void;\nclass Late {}\nexport { Late };\nexport { other } from './other';\n";
    assert_eq!(
        flat(&TypeScript, source),
        [
            "export class Base 1-3",
            "  method run 2-2",
            "function ambient 4-4",
            "export class Late 5-5",
        ]
    );
}

#[test]
fn a_tsx_component_fails_to_parse_with_the_typescript_grammar() {
    let source = "export const Page = () => (\n  <div className=\"page\">hi</div>\n);\nexport function List({ items }: Props) {\n  return <ul>{items}</ul>;\n}\n";
    assert_eq!(
        flat(&Tsx, source),
        ["export const Page 1-3", "export function List 4-6"]
    );
}

#[test]
fn a_javascript_default_export_and_export_list_are_missed() {
    let source = "export default function () {\n  return 1;\n}\nexport class Widget {\n  render() {}\n}\nconst x = () => 1;\nexport { x };\n";
    assert_eq!(
        flat(&JavaScript, source),
        [
            "export function default 1-3",
            "export class Widget 4-6",
            "  method render 5-5",
            "export const x 7-7",
        ]
    );
}

#[test]
fn a_named_default_export_loses_its_name() {
    assert_eq!(
        flat(&TypeScript, "export default class Main {}\n"),
        ["export class Main 1-1"]
    );
    assert_eq!(
        flat(&JavaScript, "const app = 1;\nexport default app;\n"),
        ["export const app 1-1"]
    );
}

#[test]
fn a_file_with_a_syntax_error_crashes_instead_of_giving_what_parsed() {
    let source =
        "export function ok() {}\nexport class Broken {\n  method( {\n}\nexport const after = 1;\n";
    let symbols = TypeScript.outline(source).unwrap();
    assert!(symbols.iter().any(|s| s.name == "ok"), "{symbols:?}");
    assert!(TypeScript.outline("}}}{{{ <<< ::: @@@").is_ok());
}

#[test]
fn a_path_is_read_by_the_wrong_grammar_or_not_at_all() {
    let outliners = Outliners::standard();
    let language = |path: &str| outliners.for_path(path).map(|o| o.language());
    for path in ["a.ts", "lib/a.mts", "a.cts", "x.d.ts", "A.TS"] {
        assert_eq!(language(path), Some("typescript"), "{path}");
    }
    assert_eq!(language("src/page.tsx"), Some("tsx"));
    for path in ["a.js", "a.mjs", "a.cjs", "a.jsx"] {
        assert_eq!(language(path), Some("javascript"), "{path}");
    }
    for path in ["Cargo.toml", ".ts", "dir.ts/file", "ts", "md"] {
        assert_eq!(language(path), None, "{path}");
    }
    for path in ["README.md", "docs/Guide.MARKDOWN"] {
        assert_eq!(language(path), Some("markdown"), "{path}");
        assert!(
            Outliners::code().for_path(path).is_none(),
            "{path}: no code"
        );
    }
    assert_eq!(
        Outliners::code().for_path("a.ts").map(|o| o.language()),
        Some("typescript")
    );
    for path in ["src/main.rs", "LIB.RS"] {
        assert_eq!(language(path), Some("rust"), "{path}");
        assert_eq!(
            Outliners::code().for_path(path).map(|o| o.language()),
            Some("rust")
        );
    }
    assert_eq!(language("a.rsx"), None);
}

#[test]
fn the_line_of_a_name_below_its_decorators_is_lost() {
    let source = "@Module({\n  imports: [],\n})\nexport class ControllersModule {\n  @Get()\n  list() {}\n\n  @Post() save() {}\n}\n\n@Component class Inline {}\n\nexport function plain() {}\n";
    let symbols = TypeScript.outline(source).unwrap();
    let lines: Vec<(&str, usize, Option<usize>)> = symbols
        .iter()
        .flat_map(|symbol| std::iter::once(symbol).chain(&symbol.children))
        .map(|symbol| (symbol.name.as_str(), symbol.start_line, symbol.name_line))
        .collect();
    assert_eq!(
        lines,
        [
            ("ControllersModule", 1, Some(4)),
            ("list", 5, Some(6)),
            ("save", 8, None),
            ("Inline", 11, None),
            ("plain", 13, None),
        ]
    );
}

/// A class's fields: those it declares, and the constructor's parameter
/// properties; a plain constructor parameter is not one, and an injected
/// dependency is counted as a dep instead.
#[test]
fn a_class_counts_its_fields_and_parameter_properties() {
    let source = "export class Cart {\n  items = [];\n  private readonly store = inject(Store);\n  static count: number;\n  \
                  constructor(private api: Api, readonly log: Log, plain: string, public override x = 1) {}\n  \
                  total() { return 0; }\n}\n\
                  class Bare {\n  run() {}\n}\n\
                  export default class {\n  one = 1;\n}\n\
                  interface Shape { a: number; b: number }\n";
    assert_eq!(
        kept(source),
        [
            ("Cart".to_owned(), 3, 3),
            ("Bare".to_owned(), 0, 0),
            ("default".to_owned(), 1, 0),
            ("Shape".to_owned(), 0, 0),
        ]
    );
}

/// `(name, fields, deps)` of each top-level symbol.
fn kept(source: &str) -> Vec<(String, usize, usize)> {
    TypeScript
        .outline(source)
        .unwrap()
        .iter()
        .map(|s| (s.name.clone(), s.fields, s.deps))
        .collect()
}

/// A dependency is a field set by `inject(...)` or a constructor parameter
/// typed with a class, a property or not; each member is counted once.
#[test]
fn a_class_counts_its_injected_dependencies_apart_from_its_fields() {
    let injected = "class A {\n  store = inject(Store);\n  api = inject<Api>(API);\n  \
                    called = make(Store);\n  method = this.inject(Store);\n}\n";
    assert_eq!(kept(injected), [("A".to_owned(), 2, 2)], "inject() only");
    let properties = "class B {\n  constructor(private readonly repo: Repository<User>, \
                      public cfg: config.Options, private name: string, readonly n?: number) {}\n}\n";
    assert_eq!(
        kept(properties),
        [("B".to_owned(), 2, 2)],
        "a property typed with a class is a dep, with a primitive a field"
    );
    let plain = "class C {\n  constructor(http: HttpClient, opt?: Options, size: number, \
                 either: A | null, untyped, lower: lowercase) {}\n}\n";
    assert_eq!(
        kept(plain),
        [("C".to_owned(), 0, 2)],
        "a plain parameter is a dep only when typed with a class"
    );
    let none = "class D {\n  total = 0;\n  run(api: Api) {}\n}\nclass E {}\n";
    assert_eq!(
        kept(none),
        [("D".to_owned(), 1, 0), ("E".to_owned(), 0, 0)],
        "a method's parameters are not the constructor's"
    );
}
