mod support;

use codeglance::repo::SingleRoot;
use codeglance::review::{Review, Row};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use support::{TempRepo, counting_outlines};

fn review(repo: &TempRepo) -> Review {
    counted(repo).0
}

fn counted(repo: &TempRepo) -> (Review, Arc<AtomicUsize>) {
    let parses = Arc::new(AtomicUsize::new(0));
    let review = Review::new(
        Box::new(SingleRoot::new(repo.root().to_path_buf())),
        counting_outlines(&parses),
    );
    (review, parses)
}

/// `name: used [path:line within]; tests [path:line]`, one line a row.
fn summary(rows: &[Row]) -> Vec<String> {
    let at = |places: &[codeglance::review::Place]| {
        places
            .iter()
            .map(|p| match &p.within {
                Some(within) => format!("{}:{} {within}", p.path, p.line),
                None => format!("{}:{}", p.path, p.line),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    rows.iter()
        .map(|row| {
            let d = &row.definition;
            let name = match &d.parent {
                Some(parent) => format!("{parent}.{}", d.name),
                None => d.name.clone(),
            };
            format!(
                "{name}: used [{}]; tests [{}]",
                at(&row.used),
                at(&row.tests)
            )
        })
        .collect()
}

fn base() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(
        "src/orders.ts",
        "export function saveOrder(order) {\n  return order;\n}\n\nexport function other() {}\n",
    )
    .write(
        "src/again.ts",
        "export function again() {\n  return saveOrder(saveOrder(0));\n}\n",
    )
    .write("src/quiet.ts", "export const quiet = 1;\n")
    .write(
        "src/cart.ts",
        "import { saveOrder } from './orders';\n\
         export class Cart {\n  \
           checkout() {\n    \
             // saveOrder(this) was the old way\n    \
             return saveOrder(this.saveOrders);\n  \
           }\n\
         }\n\
         saveOrder(null);\n",
    )
    .write(
        "src/orders.spec.ts",
        "import { saveOrder } from './orders';\nit('saves', () => saveOrder(1));\n",
    )
    .commit();
    repo
}

#[test]
fn a_changed_function_is_listed_with_its_uses_and_its_tests_apart() {
    let repo = base();
    repo.write(
        "src/orders.ts",
        "export function saveOrder(order) {\n  return { ...order };\n}\n\nexport function other() {}\n",
    );
    let (review, parses) = counted(&repo);
    let rows = review.rows("HEAD").unwrap();
    assert_eq!(
        summary(&rows),
        [
            "saveOrder: used [src/again.ts:2 again, src/cart.ts:5 Cart.checkout, src/cart.ts:8]; tests [src/orders.spec.ts:2]"
        ],
        "neither its own lines, the import, the comment nor saveOrders is a use; \
         other() was not touched; a line naming it twice is one place"
    );
    assert_eq!(
        support::count(&parses),
        4,
        "the changed file and the three that name it, never quiet.ts"
    );
    repo.write(
        "src/orders.ts",
        "export function saveOrder(order) {\n  return { ...order };\n}\n\nexport function other() {\n  return saveOrder(1);\n}\n",
    );
    let rows = review.rows("HEAD").unwrap();
    let own = rows[0]
        .used
        .iter()
        .find(|place| place.path == "src/orders.ts");
    assert_eq!(
        own.and_then(|place| place.within.as_deref()),
        Some("other"),
        "a use in its own file, outside its lines, is a use: {:?}",
        rows[0].used
    );
}

#[test]
fn of_a_class_the_members_it_touched_or_the_class_itself() {
    let repo = TempRepo::new();
    let class = |field: &str, constructor: &str, method: &str| {
        format!(
            "export class Shop {{\n  {field}\n  constructor() {{ {constructor} }}\n  open() {{ {method} }}\n  close() {{}}\n}}\n"
        )
    };
    repo.write("shop.ts", &class("a = 1;", "", ""))
        .write("use.ts", "new Shop().open();\n")
        .commit();
    let names = |repo: &TempRepo| -> Vec<String> {
        review(repo)
            .rows("HEAD")
            .unwrap()
            .iter()
            .map(|row| match &row.definition.parent {
                Some(parent) => format!("{parent}.{}", row.definition.name),
                None => row.definition.name.clone(),
            })
            .collect()
    };
    repo.write("shop.ts", &class("a = 1;", "", "return 1;"));
    assert_eq!(names(&repo), ["Shop.open"]);
    repo.write("shop.ts", &class("a = 2;", "", ""));
    assert_eq!(names(&repo), ["Shop"], "a field is the class's own line");
    repo.write("shop.ts", &class("a = 1;", "this.a = 0;", ""));
    assert_eq!(
        names(&repo),
        ["Shop"],
        "the constructor's uses are the class's"
    );
    repo.write("shop.ts", &class("a = 1;", "this.a = 0;", "return 1;"));
    assert_eq!(names(&repo), ["Shop.open"]);
}

#[test]
fn a_test_a_document_or_a_deleted_file_is_not_reviewed_and_a_new_file_is_whole() {
    let repo = base();
    repo.write(
        "src/orders.spec.ts",
        "function helper() {}\nit('again', () => helper());\n",
    )
    .write("README.md", "# saveOrder\n")
    .write(
        "src/fresh.ts",
        "export function fresh() {}\nexport const FLAG = 1;\n",
    );
    std::fs::remove_file(repo.root().join("src/cart.ts")).unwrap();
    let rows = review(&repo).rows("HEAD").unwrap();
    assert_eq!(
        summary(&rows),
        ["fresh: used []; tests []", "FLAG: used []; tests []"],
        "the deleted cart.ts is read by nothing"
    );
}

#[test]
fn a_committed_change_is_measured_from_the_ref_given() {
    let repo = base();
    repo.write(
        "src/orders.ts",
        "export function saveOrder(order) {\n  return 2;\n}\n\nexport function other() {}\n",
    )
    .commit();
    let review = review(&repo);
    assert!(review.rows("HEAD").unwrap().is_empty());
    assert_eq!(review.rows("HEAD~1").unwrap().len(), 1);
    assert_eq!(
        review.review("HEAD").unwrap(),
        "no definition in code (tests left out) changed since HEAD"
    );
    for bad in ["nope", "--output=/tmp/x", ""] {
        assert!(review.review(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_generated_file_past_the_parse_limit_is_not_searched() {
    let repo = base();
    let big = format!(
        "saveOrder();\n{}",
        "x\n".repeat(codeglance::outlines::MAX_PARSE_BYTES / 2)
    );
    repo.write("dist.js", &big).commit();
    repo.write(
        "src/orders.ts",
        "export function saveOrder(order) {\n  return 3;\n}\n\nexport function other() {}\n",
    );
    let rows = review(&repo).rows("HEAD").unwrap();
    assert!(
        rows[0].used.iter().all(|place| place.path != "dist.js"),
        "{:?}",
        rows[0].used
    );
}

#[test]
fn the_map_groups_each_file_once_and_counts_what_it_does_not_list() {
    let repo = TempRepo::new();
    repo.write(
        "lib.ts",
        "export function pick() {}\nexport function lone() {}\n",
    );
    for n in 0..7 {
        repo.write(&format!("use{n}.ts"), "pick();\npick();\n");
    }
    repo.write("one.ts", "lone();\n").commit();
    repo.write(
        "lib.ts",
        "export function pick() { return 1; }\nexport function lone() { return 2; }\n",
    );
    assert_eq!(
        review(&repo).review("HEAD").unwrap(),
        "lib.ts\n  \
           1-1  function  pick\n    \
             used   14 in 7 files: use0.ts:1, 2; use1.ts:1, 2; use2.ts:1, 2; use3.ts:1, 2; use4.ts:1, 2; … 2 more files\n    \
             tests  none names it\n  \
           2-2  function  lone\n    \
             used   1: one.ts:1\n    \
             tests  none names it\n\
         Uses are found by name: a method shares it with the methods of that name in other classes. \
         Second implementations: codeglance similar --diff HEAD"
    );
}

#[test]
fn past_the_most_listed_the_rest_is_counted_and_uses_in_one_file_need_no_count_of_files() {
    use codeglance::review::ROWS_MAX;
    let repo = TempRepo::new();
    repo.write("keep.ts", "export const keep = 1;\n").commit();
    let many: String = (0..ROWS_MAX + 2)
        .map(|n| format!("export function f{n:03}() {{}}\n"))
        .collect();
    repo.write("many.ts", &many)
        .write("calls.ts", "f000();\nf000();\n");
    let text = review(&repo).review("HEAD").unwrap();
    assert!(
        text.contains("  1-1  function  f000\n    used   2: calls.ts:1, 2\n"),
        "{text}"
    );
    assert_eq!(text.matches("  function  f").count(), ROWS_MAX);
    assert!(
        text.contains("\n… 2 more definitions: review the change in parts\n"),
        "{text}"
    );
}

#[test]
fn in_rust_a_test_in_the_file_is_a_test_and_a_use_line_is_no_use() {
    let cart = |n: u32| {
        format!(
            "pub fn total() -> u32 {{\n    {n}\n}}\n\n\
             #[cfg(test)]\n\
             mod tests {{\n    \
               use super::total;\n\n    \
               #[test]\n    \
               fn adds() {{\n        \
                 assert_eq!(total(), {n});\n    \
               }}\n\
             }}\n\n\
             #[cfg(all(test, unix))]\n\
             mod unix {{\n    \
               #[test]\n    \
               fn on_unix() {{\n        \
                 assert_eq!(super::total(), {n});\n    \
               }}\n\
             }}\n"
        )
    };
    let repo = TempRepo::new();
    repo.write("src/cart.rs", &cart(1))
        .write(
            "src/lib.rs",
            "mod total;\npub use cart::total;\npub fn sum() -> u32 {\n    total()\n}\n",
        )
        .commit();
    repo.write("src/cart.rs", &cart(2));
    let rows = review(&repo).rows("HEAD").unwrap();
    assert_eq!(
        summary(&rows),
        [
            "total: used [src/lib.rs:4 sum]; tests [src/cart.rs:11 tests.adds, src/cart.rs:19 unix.on_unix]"
        ],
        "no changed test is reviewed itself, not even in a module cfg(test) alone does not mark; \
         `mod total;` and `use` lines name, not use"
    );
    repo.commit();
    repo.write(
        "src/cart.rs",
        &cart(2).replace("use super::total;", "use super::{total};"),
    );
    assert_eq!(
        summary(&review(&repo).rows("HEAD").unwrap()),
        Vec::<String>::new(),
        "a test module whose own lines alone changed is not reviewed either"
    );
}

#[test]
fn of_one_file_at_most_a_few_lines_are_listed_and_a_symbol_is_named_once_a_run() {
    use codeglance::review::LINES_SHOWN;
    let repo = TempRepo::new();
    repo.write("lib.ts", "export function pick() {}\n");
    let calls: String = (0..LINES_SHOWN + 2).map(|_| "  pick();\n").collect();
    repo.write(
        "use.ts",
        &format!("function a() {{\n{calls}}}\nfunction b() {{\n  pick();\n}}\n"),
    )
    .commit();
    repo.write("lib.ts", "export function pick() { return 1; }\n");
    let text = review(&repo).review("HEAD").unwrap();
    assert!(
        text.contains("    used   8: use.ts:2 a, 3, 4, 5, 6, … 3 more\n"),
        "{text}"
    );
    repo.write(
        "use.ts",
        "function a() {\n  pick();\n}\nfunction b() {\n  pick();\n}\nfunction c() {\n  pick();\n}\n",
    )
    .commit();
    repo.write("lib.ts", "export function pick() { return 2; }\n");
    let text = review(&repo).review("HEAD").unwrap();
    assert!(
        text.contains("    used   3: use.ts:2 a, 5 b, 8 c\n"),
        "{text}"
    );
}
