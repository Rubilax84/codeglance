mod support;

use codeglance::outline::Outliners;
use codeglance::regions::{CodeRegions, MemoryRegions};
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
        CodeRegions::new(Box::<MemoryRegions>::default(), Outliners::code()),
    );
    (review, parses)
}

/// `name: used [path:line within | by name]; tests [path:line]`, one
/// line a row: the uses, then after `|` the places that only spell it.
fn summary(rows: &[Row]) -> Vec<String> {
    let list = |places: &[codeglance::review::Place]| {
        places
            .iter()
            .map(|p| match &p.within {
                Some(within) => format!("{}:{} {within}", p.path, p.line),
                None => format!("{}:{}", p.path, p.line),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let at = |uses: &codeglance::review::Uses| match uses.by_name.is_empty() {
        true => list(&uses.confirmed),
        false => format!("{} | {}", list(&uses.confirmed), list(&uses.by_name)),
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
            "saveOrder: used [src/cart.ts:5 Cart.checkout, src/cart.ts:8 | src/again.ts:2 again]; tests [src/orders.spec.ts:2]"
        ],
        "neither its own lines, the import, the comment nor saveOrders is a use; \
         other() was not touched; a line naming it twice is one place; \
         again.ts imports nothing, so it only spells the name"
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
        .places()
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
        rows[0].used.places().all(|place| place.path != "dist.js"),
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
        repo.write(
            &format!("use{n}.ts"),
            "import { pick } from './lib';\npick();\npick();\n",
        );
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
             used   14 in 7 files: use0.ts:2, 3; use1.ts:2, 3; use2.ts:2, 3; use3.ts:2, 3; use4.ts:2, 3; … 2 more files\n    \
             tests  none names it\n  \
           2-2  function  lone\n    \
             used   none through an import\n    \
             used by name  1: one.ts:1\n    \
             tests  none names it\n\
         Uses are names in code, not in comments or strings: \"used\" in its own file or one importing it, \
         \"by name\" with no import of it, maybe another symbol or an injected use. \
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
    repo.write("many.ts", &many).write(
        "calls.ts",
        "import { f000 } from './many';\nf000();\nf000();\n",
    );
    let text = review(&repo).review("HEAD").unwrap();
    assert!(
        text.contains("  1-1  function  f000\n    used   2: calls.ts:2, 3\n"),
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
        &format!("import {{ pick }} from './lib';\nfunction a() {{\n{calls}}}\nfunction b() {{\n  pick();\n}}\n"),
    )
    .commit();
    repo.write("lib.ts", "export function pick() { return 1; }\n");
    let text = review(&repo).review("HEAD").unwrap();
    assert!(
        text.contains("    used   8: use.ts:3 a, 4, 5, 6, 7, … 3 more\n"),
        "{text}"
    );
    repo.write(
        "use.ts",
        "import { pick } from './lib';\nfunction a() {\n  pick();\n}\nfunction b() {\n  pick();\n}\nfunction c() {\n  pick();\n}\n",
    )
    .commit();
    repo.write("lib.ts", "export function pick() { return 2; }\n");
    let text = review(&repo).review("HEAD").unwrap();
    assert!(
        text.contains("    used   3: use.ts:3 a, 6 b, 9 c\n"),
        "{text}"
    );
}

/// `Board struct 2 fields 3 methods 1 traits: path:line-end(methods) …`.
fn shapes(repo: &TempRepo) -> Vec<String> {
    review(repo)
        .shapes("HEAD")
        .unwrap()
        .iter()
        .map(|shape| {
            let parts: Vec<String> = shape
                .parts
                .iter()
                .map(|p| {
                    let of = p
                        .of_trait
                        .as_deref()
                        .map_or(String::new(), |t| format!(" {t}"));
                    format!("{}:{}-{}({}){of}", p.path, p.line, p.end_line, p.methods)
                })
                .collect();
            format!(
                "{} {} {} fields {} methods {} traits {} files: {}",
                shape.name,
                shape.kind.label(),
                shape.fields,
                shape.methods(),
                shape.traits(),
                shape.files(),
                parts.join(" ")
            )
        })
        .collect()
}

fn boards() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(
        "src/ui/board.rs",
        "pub struct Board {\n    a: u32,\n    b: u32,\n}\n\nimpl Board {\n    const SIDE: u32 = 2;\n    pub fn new() -> Board {\n        Board { a: 0, b: 0 }\n    }\n}\n",
    )
    .write(
        "src/ui/draw.rs",
        "use super::board::Board;\n\nimpl Board {\n    fn draw(&self) {}\n    fn size(&self) -> u32 {\n        1\n    }\n}\n\n\
         impl std::fmt::Display for Board {\n    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {\n        Ok(())\n    }\n}\n\nstruct Pen;\n\nimpl Pen {\n    fn ink(&self) {}\n}\n",
    )
    .write(
        "src/other/board.rs",
        "pub struct Board;\n\nimpl Board {\n    fn elsewhere(&self) {}\n}\n",
    )
    .write(
        "src/lib.rs",
        "pub trait Sized2 {\n    fn size(&self) -> u32;\n}\n\npub fn free() -> u32 {\n    1\n}\n",
    )
    .commit();
    repo
}

/// A struct is measured with every `impl` of it, in whichever files: its
/// own methods summed, a trait's counted apart, a struct of the same name
/// in another folder with its own `impl`s kept out, each type once.
#[test]
fn a_grown_struct_is_measured_whole_across_its_files() {
    let repo = boards();
    repo.write(
        "src/ui/board.rs",
        "pub struct Board {\n    a: u32,\n    b: u32,\n}\n\nimpl Board {\n    const SIDE: u32 = 2;\n    pub fn new() -> Board {\n        Board { b: 0, a: 0 }\n    }\n}\n",
    );
    repo.write(
        "src/ui/draw.rs",
        "use super::board::Board;\n\nimpl Board {\n    fn draw(&self) { let _ = 1; }\n    fn size(&self) -> u32 {\n        2\n    }\n}\n\n\
         impl std::fmt::Display for Board {\n    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {\n        Ok(())\n    }\n}\n\nstruct Pen;\n\nimpl Pen {\n    fn ink(&self) {}\n}\n",
    );
    assert_eq!(
        shapes(&repo),
        ["Board struct 2 fields 3 methods 1 traits 2 files: \
          src/ui/board.rs:1-4(0) src/ui/board.rs:6-11(1) src/ui/draw.rs:3-8(2) \
          src/ui/draw.rs:10-14(1) std::fmt::Display"]
    );
}

/// Of two types of one name, the change grows the one nearest its file.
#[test]
fn of_two_types_of_one_name_the_nearest_is_the_one_grown() {
    let repo = boards();
    repo.write(
        "src/other/board.rs",
        "pub struct Board;\n\nimpl Board {\n    fn elsewhere(&self) { let _ = 2; }\n}\n",
    );
    assert_eq!(
        shapes(&repo),
        ["Board struct 0 fields 1 methods 0 traits 1 files: \
          src/other/board.rs:1-1(0) src/other/board.rs:3-5(1)"]
    );
}

/// A field added grows the struct; a trait's method or a free function
/// grows no type.
#[test]
fn a_changed_definition_grows_its_type_and_a_trait_or_a_function_none() {
    let repo = boards();
    repo.write(
        "src/lib.rs",
        "pub trait Sized2 {\n    fn size(&self) -> u64;\n}\n\npub fn free() -> u32 {\n    2\n}\n",
    );
    assert_eq!(shapes(&repo), Vec::<String>::new());
    repo.write(
        "src/ui/board.rs",
        "pub struct Board {\n    a: u32,\n    b: u32,\n    c: u32,\n}\n\nimpl Board {\n    const SIDE: u32 = 2;\n    pub fn new() -> Board {\n        Board { a: 0, b: 0 }\n    }\n}\n",
    );
    let grown = shapes(&repo);
    assert_eq!(grown.len(), 1, "{grown:?}");
    assert!(
        grown[0].starts_with("Board struct 3 fields 3 methods 1 traits 2 files"),
        "{grown:?}"
    );
}

/// A class's members are its methods; its fields are counted by the outline.
#[test]
fn a_grown_class_is_measured_by_its_members_and_fields() {
    let repo = base();
    repo.write(
        "src/cart.ts",
        "import { saveOrder } from './orders';\n\
         export class Cart {\n  \
           checkout() {\n    \
             return saveOrder(this.items);\n  \
           }\n\
         }\n\
         saveOrder(null);\n",
    );
    assert_eq!(
        shapes(&repo),
        ["Cart class 0 fields 1 methods 0 traits 1 files: src/cart.ts:2-6(1)"]
    );
    let text = review(&repo).review("HEAD").unwrap();
    assert!(
        text.contains(
            "\n  Cart  class  0 fields, 1 methods, 5 lines in 1 file\n    src/cart.ts:2-6\n"
        ),
        "{text}"
    );
}

/// Of two types of one name as near, the first by path is the one.
#[test]
fn of_two_types_as_near_the_first_by_path_is_grown() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "pub struct Twin {\n    a: u32,\n}\n")
        .write("src/b.rs", "pub struct Twin;\n")
        .write("src/c.rs", "impl Twin {\n    fn one(&self) {}\n}\n")
        .commit();
    repo.write(
        "src/c.rs",
        "impl Twin {\n    fn one(&self) { let _ = 1; }\n}\n",
    );
    assert_eq!(
        shapes(&repo),
        ["Twin struct 1 fields 1 methods 0 traits 2 files: src/a.rs:1-3(0) src/c.rs:1-3(1)"]
    );
}

fn crowded(methods: usize, fields: usize) -> String {
    let repo = TempRepo::new();
    let fields: String = (0..fields).map(|n| format!("    f{n}: u32,\n")).collect();
    let methods: String = (0..methods)
        .map(|n| format!("    fn m{n}(&self) {{}}\n"))
        .collect();
    repo.write("big.rs", &format!("pub struct Big {{\n{fields}}}\n"))
        .write("big_impl.rs", &format!("impl Big {{\n{methods}}}\n"))
        .commit();
    repo.write(
        "big_impl.rs",
        &format!("impl Big {{\n{methods}    fn added(&self) {{}}\n}}\n"),
    );
    let text = review(&repo).review("HEAD").unwrap();
    text.lines()
        .find(|line| line.starts_with("  Big  struct"))
        .unwrap_or_else(|| panic!("{text}"))
        .to_owned()
}

/// Past `MANY_METHODS` or `MANY_FIELDS` the type is asked whether it
/// still does one job; at them, not.
#[test]
fn a_type_past_the_limits_is_asked_whether_it_does_one_job() {
    use codeglance::review::{MANY_FIELDS, MANY_METHODS};
    assert_eq!(
        crowded(MANY_METHODS - 1, MANY_FIELDS),
        format!(
            "  Big  struct  {MANY_FIELDS} fields, {MANY_METHODS} methods, {} lines in 2 files",
            MANY_FIELDS + 2 + MANY_METHODS + 2
        )
    );
    assert!(crowded(MANY_METHODS, MANY_FIELDS).ends_with(&format!(
        "files  past {MANY_METHODS} methods: one job still?"
    )));
    assert!(
        crowded(0, MANY_FIELDS + 1)
            .ends_with(&format!("files  past {MANY_FIELDS} fields: one job still?"))
    );
    assert!(crowded(MANY_METHODS, MANY_FIELDS + 1).ends_with(&format!(
        "past {MANY_METHODS} methods and {MANY_FIELDS} fields: one job still?"
    )));
}

/// The parts are listed by file, each file once, at most `FILES_SHOWN`;
/// a trait's `impl` is counted beside the methods.
#[test]
fn the_parts_of_a_grown_type_are_listed_by_file_and_the_rest_counted() {
    use codeglance::review::FILES_SHOWN;
    let repo = TempRepo::new();
    repo.write("a.rs", "pub struct Wide {\n    x: u32,\n}\nimpl Clone for Wide {\n    fn clone(&self) -> Wide {\n        todo!()\n    }\n}\n");
    for n in 0..FILES_SHOWN + 1 {
        repo.write(
            &format!("p{n}.rs"),
            &format!("impl Wide {{\n    fn w{n}(&self) {{}}\n}}\n"),
        );
    }
    repo.commit();
    repo.write("p0.rs", "impl Wide {\n    fn w0(&self) { let _ = 0; }\n}\n");
    let text = review(&repo).review("HEAD").unwrap();
    let at = text
        .find("Types it grows")
        .unwrap_or_else(|| panic!("{text}"));
    assert_eq!(
        text[at..].lines().take(3).collect::<Vec<_>>(),
        [
            "Types it grows, whole: read every part before a SOLID verdict",
            &format!(
                "  Wide  struct  1 fields, {} methods, 1 trait impls, {} lines in {} files",
                FILES_SHOWN + 1,
                8 + 3 * (FILES_SHOWN + 1),
                FILES_SHOWN + 2
            ),
            "    a.rs:1-3, 4-8; p0.rs:1-3; p1.rs:1-3; p2.rs:1-3; p3.rs:1-3; … 2 more files",
        ]
    );
}

/// A TypeScript class with `deps` constructor dependencies, one of its
/// methods changed: its line of "Types it grows".
fn injected(deps: usize) -> String {
    let repo = TempRepo::new();
    let parameters: Vec<String> = (0..deps).map(|n| format!("d{n}: D{n}")).collect();
    let class = |body: &str| {
        format!(
            "export class Svc {{\n  constructor({}) {{}}\n  run() {{ {body} }}\n}}\n",
            parameters.join(", ")
        )
    };
    repo.write("svc.ts", &class("")).commit();
    repo.write("svc.ts", &class("return 1;"));
    let text = review(&repo).review("HEAD").unwrap();
    text.lines()
        .find(|line| line.starts_with("  Svc  class"))
        .unwrap_or_else(|| panic!("{text}"))
        .to_owned()
}

/// A class's injected dependencies are shown after its fields, only when
/// it has some, and past `MANY_DEPS` it is asked whether it does one job.
#[test]
fn a_grown_class_shows_its_deps_and_is_asked_past_the_limit() {
    use codeglance::review::MANY_DEPS;
    assert_eq!(
        injected(0),
        "  Svc  class  0 fields, 2 methods, 4 lines in 1 file"
    );
    assert_eq!(
        injected(MANY_DEPS),
        format!("  Svc  class  0 fields, {MANY_DEPS} deps, 2 methods, 4 lines in 1 file")
    );
    assert_eq!(
        injected(MANY_DEPS + 1),
        format!(
            "  Svc  class  0 fields, {} deps, 2 methods, 4 lines in 1 file  \
             past {MANY_DEPS} deps: one job still?",
            MANY_DEPS + 1
        )
    );
}

/// `review --strict`'s verdict: each limit a grown type is past, none at
/// the limits, the text the same as the review's.
#[test]
fn the_verdict_names_each_limit_a_grown_type_is_past() {
    use codeglance::review::{Breach, MANY_FIELDS, MANY_METHODS};
    let verdict = |methods: usize, fields: usize| {
        let repo = TempRepo::new();
        let fields: String = (0..fields).map(|n| format!("    f{n}: u32,\n")).collect();
        let methods: String = (0..methods)
            .map(|n| format!("    fn m{n}(&self) {{}}\n"))
            .collect();
        repo.write("big.rs", &format!("pub struct Big {{\n{fields}}}\n"))
            .write("big_impl.rs", &format!("impl Big {{\n{methods}}}\n"))
            .commit();
        repo.write(
            "big_impl.rs",
            &format!("impl Big {{\n{methods}    fn added(&self) {{}}\n}}\n"),
        );
        let review = review(&repo);
        let verdict = review.verdict("HEAD").unwrap();
        assert_eq!(verdict.text, review.review("HEAD").unwrap());
        assert_eq!(
            verdict.breaches,
            review.impact("HEAD", 2, false).unwrap().breaches
        );
        verdict.breaches
    };
    assert_eq!(verdict(MANY_METHODS - 1, MANY_FIELDS), []);
    let past = verdict(MANY_METHODS, MANY_FIELDS + 1);
    assert_eq!(
        past,
        [
            Breach {
                name: "Big".into(),
                path: "big.rs".into(),
                what: "methods",
                has: MANY_METHODS + 1,
                most: MANY_METHODS,
            },
            Breach {
                name: "Big".into(),
                path: "big.rs".into(),
                what: "fields",
                has: MANY_FIELDS + 1,
                most: MANY_FIELDS,
            },
        ]
    );
    assert_eq!(
        past[0].to_string(),
        format!(
            "big.rs: Big has {} methods, past {MANY_METHODS}",
            MANY_METHODS + 1
        )
    );
}

/// Six functions, the last returning `last`.
fn six(last: u32) -> String {
    let mut source: String = (1..6)
        .map(|n| format!("export function f{n}() {{ return {n}; }}\n"))
        .collect();
    source.push_str(&format!("export function f6() {{ return {last}; }}\n"));
    source
}

/// A file moved is compared with what it was at its old path: only what
/// changed in it is reviewed, and nothing when it was only moved.
#[test]
fn a_renamed_file_is_reviewed_for_what_changed_in_it_only() {
    let repo = TempRepo::new();
    repo.write("old.ts", &six(6)).commit();
    repo.git(&["mv", "old.ts", "new.ts"]);
    let names = |repo: &TempRepo| -> Vec<String> {
        review(repo)
            .rows("HEAD")
            .unwrap()
            .iter()
            .map(|row| format!("{}:{}", row.definition.path, row.definition.name))
            .collect()
    };
    assert_eq!(names(&repo), Vec::<String>::new(), "only moved");
    repo.write("new.ts", &six(60));
    assert_eq!(names(&repo), ["new.ts:f6"]);
}

#[test]
fn completeness_follows_a_changed_interface_member_to_an_unchanged_implementation() {
    let repo = TempRepo::new();
    repo.write("port.ts","export interface Port {\n  save(): number;\n}\n")
        .write("disk.ts","import {Port} from './port';\nexport class Disk implements Port { save(){return 1;} }\n").commit();
    repo.write(
        "port.ts",
        "export interface Port {\n  save(key: string): number;\n}\n",
    );
    let report = review(&repo).completeness("HEAD", 2, false).unwrap().text;
    assert!(
        report.contains("Implemented by  disk.ts:2") && report.contains("No linked test found"),
        "{report}"
    );
}

#[test]
fn completeness_follows_callers_by_evidence_not_by_a_shared_name() {
    let repo = TempRepo::new();
    repo.write(
        "a.js",
        "export function helper(){return 1;}\nexport function run(){return helper();}\n",
    )
    .write("b.js", "export function run(){return 0;}\n")
    .write("b.test.js", "import {run} from './b';\nrun();\n")
    .write("a.test.js", "import {run} from './a';\nrun();\n")
    .commit();
    repo.write(
        "a.js",
        "export function helper(){return 2;}\nexport function run(){return helper();}\n",
    );
    let report = review(&repo).completeness("HEAD", 2, false).unwrap().text;
    assert!(
        report.contains("Run test (unchanged)  a.test.js"),
        "{report}"
    );
    assert!(!report.contains("b.test.js"), "{report}");
    let shallow = review(&repo).completeness("HEAD", 1, false).unwrap().text;
    assert!(
        !shallow.contains("a.test.js") && shallow.contains("No linked test found"),
        "{shallow}"
    );
}
