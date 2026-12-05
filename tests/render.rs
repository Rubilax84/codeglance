mod support;

use codeglance::find::FIND_MAX;
use codeglance::outline::{Outline, Symbol, SymbolKind};
use codeglance::render::{self, MAX_LINES};
use support::{TempRepo, count};

fn function(name: &str, line: usize) -> Symbol {
    Symbol {
        kind: SymbolKind::Function,
        name: name.into(),
        exported: true,
        decorator: None,
        start_line: line,
        end_line: line,
        name_line: None,
        children: Vec::new(),
        fields: 0,
        deps: 0,
    }
}

#[test]
fn a_huge_outline_floods_the_context_or_hides_that_it_was_cut() {
    let symbols = (1..=MAX_LINES + 25)
        .map(|n| function(&format!("f{n}"), n))
        .collect();
    let outline = Outline {
        parsed_as: "typescript".into(),
        lines: MAX_LINES + 25,
        symbols,
    };
    let text = render::file_outline(&outline);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), MAX_LINES + 2);
    assert_eq!(lines[MAX_LINES - 1], "export function f400 L400-400");
    assert_eq!(lines[MAX_LINES], "… 25 more (narrow the path)");
    assert_eq!(lines[MAX_LINES + 1], "425 lines");
}

#[test]
fn a_big_directory_is_outlined_past_the_cap_or_the_rest_is_not_counted() {
    let repo = TempRepo::new();
    for n in 0..MAX_LINES + 5 {
        repo.write(
            &format!("src/f{n:03}.ts"),
            &format!("export const v{n} = {n};\n"),
        );
    }
    repo.commit();
    let (tools, parses) = repo.tools();
    let text = tools.map_project("src").unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "dir src  405 files");
    assert_eq!(lines[1], "f000.ts  1  const v0 L1-1");
    assert_eq!(lines.len(), 1 + MAX_LINES + 1);
    assert_eq!(*lines.last().unwrap(), "… 5 more (narrow the path)");
    assert_eq!(count(&parses), MAX_LINES, "files past the cap are not read");
}

#[test]
fn a_map_row_shows_private_symbols_or_drops_the_decorator_and_line_count() {
    let repo = TempRepo::new();
    repo.write(
        "libs/orders/src/page.ts",
        "@Component({})\nexport class OrdersPage {\n  open() {}\n}\nfunction local() {}\n",
    )
    .write("libs/orders/src/styles.css", "a {}\nb {}\n")
    .write("libs/orders/logo.png", "\u{0}PNG")
    .commit();
    let (tools, _) = repo.tools();
    assert_eq!(
        tools.map_project("libs/orders").unwrap(),
        "dir libs/orders  3 files\n\
         logo.png  binary\n\
         src/page.ts  5  @Component class OrdersPage L1-4  (declared at L2)\n\
         src/styles.css  2"
    );
    assert_eq!(
        tools.map_file("libs/orders/src/page.ts").unwrap(),
        "export @Component class OrdersPage L1-4  (declared at L2)\n  method open L3-3\nfunction local L5-5\n5 lines"
    );
    assert_eq!(
        tools.map_file("libs/orders/src/styles.css").unwrap(),
        "2 lines"
    );
    assert!(
        tools
            .map_file("libs/orders")
            .unwrap_err()
            .to_string()
            .contains("directory")
    );
}

#[test]
fn a_prefix_match_is_listed_before_the_exact_definition() {
    let repo = TempRepo::new();
    repo.write(
        "a/lines.ts",
        "export class OrderLine {}\nexport function orders() {}\n",
    )
    .write("b/other.ts", "export class Basket {\n  order() {}\n}\n")
    .write("z/order.ts", "export interface Order {}\n")
    .commit();
    let (tools, _) = repo.tools();
    assert_eq!(
        tools.find_symbol("Order", None).unwrap(),
        "z/order.ts:1  interface  Order\n\
         a/lines.ts:1  class  OrderLine\n\
         a/lines.ts:2  function  orders\n\
         b/other.ts:2  method  order  (in Basket)"
    );
    assert_eq!(
        tools.find_symbol("order", Some("b")).unwrap(),
        "b/other.ts:2  method  order  (in Basket)"
    );
    assert!(
        tools
            .find_symbol("Nothing", None)
            .unwrap()
            .starts_with("no definition")
    );
    assert!(tools.find_symbol("  ", None).is_err());
}

#[test]
fn find_lists_every_match_however_many_or_hides_the_rest() {
    let repo = TempRepo::new();
    let source: String = (0..FIND_MAX + 10)
        .map(|n| format!("export function item{n:02}() {{}}\n"))
        .collect();
    repo.write("items.ts", &source).commit();
    let (tools, _) = repo.tools();
    let text = tools.find_symbol("item", None).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), FIND_MAX + 1);
    assert_eq!(lines[0], "items.ts:1  function  item00");
    assert_eq!(*lines.last().unwrap(), "… 10 more (narrow the path)");
}

#[test]
fn a_decorated_class_shows_only_the_line_of_its_decorator() {
    let repo = TempRepo::new();
    repo.write(
        "src/app.module.ts",
        "@Module({\n  imports: [],\n})\nexport class AppModule {}\n",
    )
    .commit();
    let (tools, _) = repo.tools();
    let outline = tools.map_file("src/app.module.ts").unwrap();
    assert!(
        outline.contains("export @Module class AppModule L1-4  (declared at L4)"),
        "{outline}"
    );
    let found = tools.find_symbol("AppModule", None).unwrap();
    assert_eq!(
        found,
        "src/app.module.ts:1  class  AppModule  (declared at L4)"
    );
}
