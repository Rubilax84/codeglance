mod support;

use codeglance::body::{BODY_MAX_LINES, READ_MAX};
use support::TempRepo;

#[test]
fn a_definition_comes_with_its_lines_numbered_from_its_decorator() {
    let repo = TempRepo::new();
    repo.write(
        "src/orders.ts",
        "import x from 'x';\n\
         @Injectable()\n\
         export class Orders {\n  \
           load() {\n    return 1;\n  }\n\
         }\n",
    )
    .commit();
    let (tools, _) = repo.tools();
    assert_eq!(
        tools.read_symbol("Orders", None).unwrap(),
        "src/orders.ts:2-7  class  Orders  (declared at L3)\n\
         2\t@Injectable()\n\
         3\texport class Orders {\n\
         4\t  load() {\n\
         5\t    return 1;\n\
         6\t  }\n\
         7\t}"
    );
    assert_eq!(
        tools.read_symbol(" load ", None).unwrap(),
        "src/orders.ts:4-6  method  load  (in Orders)\n\
         4\t  load() {\n\
         5\t    return 1;\n\
         6\t  }"
    );
}

#[test]
fn class_dot_method_picks_one_of_the_methods_of_that_name() {
    let repo = TempRepo::new();
    repo.write(
        "a/cart.ts",
        "export class Cart {\n  add() { return 'cart'; }\n}\n",
    )
    .write(
        "b/basket.ts",
        "export class Basket {\n  add() { return 'basket'; }\n}\n",
    )
    .commit();
    let (tools, _) = repo.tools();
    let both = tools.read_symbol("add", None).unwrap();
    assert!(
        both.contains("a/cart.ts:2-2  method  add  (in Cart)")
            && both.contains("b/basket.ts:2-2  method  add  (in Basket)"),
        "{both}"
    );
    assert_eq!(
        tools.read_symbol("Basket.add", None).unwrap(),
        "b/basket.ts:2-2  method  add  (in Basket)\n2\t  add() { return 'basket'; }"
    );
    assert_eq!(
        tools.read_symbol("add", Some("a")).unwrap(),
        "a/cart.ts:2-2  method  add  (in Cart)\n2\t  add() { return 'cart'; }",
        "the target narrows it"
    );
}

#[test]
fn past_the_most_shown_the_rest_of_the_name_is_counted() {
    let repo = TempRepo::new();
    for n in 0..READ_MAX + 2 {
        repo.write(&format!("f{n}.ts"), "export function save() {}\n");
    }
    repo.commit();
    let (tools, _) = repo.tools();
    let text = tools.read_symbol("save", None).unwrap();
    assert_eq!(
        text.matches("export function save").count(),
        READ_MAX,
        "{text}"
    );
    assert!(text.starts_with("f0.ts:1-1"), "path order: {text}");
    assert!(
        text.ends_with(
            "… 2 more of that name, not shown:\n\
             f3.ts:1  function  save\n\
             f4.ts:1  function  save\n\
             Read one by its path: target (`--in <dir-or-file>` on the command line), \
             or `Class.method`."
        ),
        "{text}"
    );
    let one = tools.read_symbol("save", Some("f4.ts")).unwrap();
    assert_eq!(
        one,
        "f4.ts:1-1  function  save\n1\texport function save() {}"
    );
}

#[test]
fn no_more_than_the_most_shown_names_nothing_hidden() {
    let repo = TempRepo::new();
    for n in 0..READ_MAX {
        repo.write(&format!("f{n}.ts"), "export function save() {}\n");
    }
    repo.commit();
    let (tools, _) = repo.tools();
    let text = tools.read_symbol("save", None).unwrap();
    assert_eq!(text.matches("function  save").count(), READ_MAX, "{text}");
    assert!(!text.contains("not shown"), "{text}");
}

#[test]
fn a_long_definition_is_cut_and_says_where_it_ends() {
    let repo = TempRepo::new();
    let body: String = (0..BODY_MAX_LINES + 10)
        .map(|n| format!("  const v{n} = {n};\n"))
        .collect();
    repo.write("big.ts", &format!("export function big() {{\n{body}}}\n"))
        .commit();
    let (tools, _) = repo.tools();
    let text = tools.read_symbol("big", None).unwrap();
    let end = BODY_MAX_LINES + 12;
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], format!("big.ts:1-{end}  function  big"));
    assert_eq!(lines.len(), 1 + BODY_MAX_LINES + 1);
    assert_eq!(
        *lines.last().unwrap(),
        format!("… 12 more lines to L{end}: read them, or read_symbol one method of it")
    );
}

#[test]
fn an_edit_not_committed_yet_is_what_is_shown() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function total() {\n  return 1;\n}\n")
        .commit();
    repo.write(
        "a.ts",
        "// moved\nexport function total() {\n  return 2;\n}\n",
    );
    let (tools, _) = repo.tools();
    assert_eq!(
        tools.read_symbol("total", None).unwrap(),
        "a.ts:2-4  function  total\n2\texport function total() {\n3\t  return 2;\n4\t}"
    );
}

#[test]
fn without_the_exact_name_the_names_that_start_with_it_are_listed() {
    let repo = TempRepo::new();
    repo.write(
        "a.ts",
        "export function saveOrder() {}\nexport class Cart {\n  add() {}\n}\n",
    )
    .commit();
    let (tools, _) = repo.tools();
    assert_eq!(
        tools.read_symbol("save", None).unwrap(),
        "no definition named exactly `save`; these start with `save`:\n\
         a.ts:1  function  saveOrder"
    );
    assert_eq!(
        tools.read_symbol("Basket.add", None).unwrap(),
        "no definition named exactly `Basket.add`; these start with `add`:\n\
         a.ts:3  method  add  (in Cart)"
    );
    assert_eq!(
        tools.read_symbol("nothing", None).unwrap(),
        "no definition of `nothing`"
    );
    assert!(tools.read_symbol("  ", None).is_err());
}

#[test]
fn a_file_git_does_not_know_or_ignores_is_never_read() {
    let repo = TempRepo::new();
    repo.write(".gitignore", "secret.ts\n")
        .write("a.ts", "export const a = 1;\n")
        .commit();
    repo.write("secret.ts", "export function leaked() {}\n");
    let (tools, _) = repo.tools();
    assert_eq!(
        tools.read_symbol("leaked", None).unwrap(),
        "no definition of `leaked`"
    );
    assert!(
        tools.read_symbol("a", Some("../")).is_err(),
        "outside the repository"
    );
}

#[test]
fn a_rust_method_is_read_as_its_type_s_whether_its_impl_is_a_trait_s_or_not() {
    let repo = TempRepo::new();
    repo.write(
        "src/cart.rs",
        "pub struct Cart;\n\nimpl Cart {\n    pub fn total(&self) -> u32 {\n        1\n    }\n}\n\n\
         impl std::fmt::Display for Cart {\n    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {\n        write!(f, \"cart\")\n    }\n}\n",
    )
    .commit();
    let (tools, _) = repo.tools();
    let total = tools.read_symbol("Cart.total", None).unwrap();
    assert!(
        total.starts_with("src/cart.rs:4-6  method  total  (in Cart)\n"),
        "{total}"
    );
    let fmt = tools.read_symbol("Cart.fmt", None).unwrap();
    assert!(
        fmt.starts_with("src/cart.rs:10-12  method  fmt  (in std::fmt::Display for Cart)\n"),
        "{fmt}"
    );
}

#[test]
fn several_names_are_read_in_one_call_and_a_missing_one_takes_a_line() {
    let repo = TempRepo::new();
    repo.write(
        "a.ts",
        "export function saveOrder() {}\nexport class Cart {\n  add() {}\n}\n",
    )
    .commit();
    let (tools, _) = repo.tools();
    assert_eq!(
        tools
            .read_symbol("Cart.add saveOrder, save nothing", None)
            .unwrap(),
        "a.ts:3-3  method  add  (in Cart)\n3\t  add() {}\n\n\
         a.ts:1-1  function  saveOrder\n1\texport function saveOrder() {}\n\n\
         no definition named exactly `save`; 1 start with it: find_symbol\n\n\
         no definition of `nothing`"
    );
    assert!(
        tools.read_symbol("a b", Some("../")).is_err(),
        "one scope for all"
    );
}

#[test]
fn several_names_are_found_in_one_call() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function save() {}\nexport class Cart {}\n")
        .commit();
    let (tools, _) = repo.tools();
    assert_eq!(
        tools.find_symbol("save Cart gone", None).unwrap(),
        "a.ts:1  function  save\n\na.ts:2  class  Cart\n\nno definition of `gone`"
    );
    assert_eq!(
        tools.find_symbol("gone", None).unwrap(),
        "no definition of `gone`"
    );
}
