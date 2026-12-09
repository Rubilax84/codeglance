//! Which places a review counts as uses of a changed definition: a name in
//! code, not another symbol's, reached the way its kind is, and ranked by
//! whether its file imports the definition's module.

mod support;

use codeglance::outline::{Outliner, Outliners, Symbol, TypeScript};
use support::TempRepo;
use support::review::{changed, review_with, uses_of};

const WORDS: &str = "export const PT = 1;\nexport const ES = 2;\n";
const WORDS_CHANGED: &str = "export const PT = 3;\nexport const ES = 2;\n";

#[test]
fn a_name_in_a_string_or_a_comment_is_no_use_and_in_a_template_s_code_it_is() {
    let repo = changed(
        &[
            ("words.ts", WORDS),
            (
                "letters.ts",
                "import { ES } from './words';\n\
                 const key = 'PT'; // PT, not a use\n\
                 /** PT in a doc */\n\
                 const text = `PT ${PT} PT`;\n\
                 const re = /PT/;\n",
            ),
        ],
        "words.ts",
        WORDS_CHANGED,
    );
    assert_eq!(
        uses_of(&repo, "PT"),
        "letters.ts:4 | - / tests - | -",
        "only the template's ${{PT}}, and in a file that imports words.ts"
    );
}

#[test]
fn in_rust_a_doc_comment_a_string_or_an_attribute_s_text_is_no_use() {
    let repo = changed(
        &[
            ("src/cart.rs", "pub fn total() -> u32 {\n    1\n}\n"),
            (
                "src/till.rs",
                "use crate::cart::total;\n\
                 /// Calls total twice.\n\
                 pub fn sum() -> u32 {\n    \
                   let _ = \"total\";\n    \
                   total() /* total */ + total()\n\
                 }\n",
            ),
        ],
        "src/cart.rs",
        "pub fn total() -> u32 {\n    2\n}\n",
    );
    assert_eq!(uses_of(&repo, "total"), "src/till.rs:5 | - / tests - | -");
}

#[test]
fn a_file_with_its_own_symbol_of_the_name_uses_its_own_unless_it_imports_the_definition() {
    let shadow = "export const PT = 9;\nexport function f() {\n  return PT;\n}\n";
    let repo = changed(
        &[
            ("words.ts", WORDS),
            ("own.ts", shadow),
            ("plain.ts", "export function g() {\n  return PT;\n}\n"),
            (
                "both.ts",
                &format!("import {{ ES }} from './words';\n{shadow}"),
            ),
        ],
        "words.ts",
        WORDS_CHANGED,
    );
    assert_eq!(
        uses_of(&repo, "PT"),
        "both.ts:4 | plain.ts:2 / tests - | -",
        "own.ts declares PT and imports nothing: its own; both.ts imports words.ts: \
         kept as a use, its own declaration not; plain.ts declares nothing: a name only"
    );
}

#[test]
fn a_member_s_key_is_no_use_and_a_local_of_the_name_is_the_file_s_own() {
    let repo = changed(
        &[
            ("words.ts", WORDS),
            (
                "keys.ts",
                "export const names = { PT: 'Portugal', ES };\nexport class K {\n  PT = 1;\n  ES() {}\n}\n",
            ),
            (
                "local.ts",
                "export function f(PT) {\n  return PT;\n}\nfor (const ES of []) ES;\n",
            ),
            (
                "both.ts",
                "import { ES } from './words';\nexport function g() {\n  const PT = 1;\n  return PT + ES;\n}\n",
            ),
        ],
        "words.ts",
        "export const PT = 3;\nexport const ES = 4;\n",
    );
    assert_eq!(
        uses_of(&repo, "PT"),
        "both.ts:4 | - / tests - | -",
        "keys.ts names a key; local.ts binds its own PT; both.ts imports words.ts, \
         so its PT is kept, the binding itself not"
    );
    assert_eq!(
        uses_of(&repo, "ES"),
        "both.ts:4 | keys.ts:1 / tests - | -",
        "a shorthand {{ ES }} uses it; a loop variable is local.ts's own"
    );
}

#[test]
fn a_top_level_name_on_a_value_is_no_use_and_on_an_imported_module_it_is() {
    let repo = changed(
        &[
            ("words.ts", WORDS),
            (
                "a.ts",
                "import * as words from './words';\nwords.PT;\nthis.reader.PT;\ncopy.PT();\n",
            ),
            (
                "routes.ts",
                "const load = () => import('./words').then((m) => m.PT);\n",
            ),
            (
                "b.ts",
                "import { other } from './other';\ncopy.PT;\nother.PT;\n",
            ),
        ],
        "words.ts",
        WORDS_CHANGED,
    );
    assert_eq!(
        uses_of(&repo, "PT"),
        "a.ts:2 a.ts:3 a.ts:4 routes.ts:1 | b.ts:3 / tests - | -",
        "a file that imports words.ts keeps every member access, a dynamic import's \
         m.PT included; elsewhere only through an imported word (other, a name only), \
         never on a value"
    );
}

const SESSION: &str = "pub struct Session;\n\nimpl Session {\n    pub fn new() -> Session {\n        Session\n    }\n\n    pub fn event(&self) {}\n}\n";
const SESSION_CHANGED: &str = "pub struct Session;\n\nimpl Session {\n    pub fn new() -> Session {\n        Session {}\n    }\n\n    pub fn event(&self) { let _ = 1; }\n}\n";

fn sessions(extra: &[(&str, &str)]) -> TempRepo {
    let mut files = vec![("src/board/session.rs", SESSION)];
    files.extend_from_slice(extra);
    changed(&files, "src/board/session.rs", SESSION_CHANGED)
}

#[test]
fn a_method_is_reached_through_its_type_and_never_through_another_type_or_bare() {
    let repo = sessions(&[
        (
            "src/main.rs",
            "use crate::board::session::Session;\n\
             fn main() {\n    \
               let s = Session::new();\n    \
               let a = std::sync::Arc::new(1);\n    \
               let v = Vec::new();\n    \
               new();\n\
             }\n",
        ),
        (
            "src/other.rs",
            "struct Other;\nimpl Other {\n    fn new() -> Other {\n        Self::new()\n    }\n}\nfn make() {\n    Session::new();\n}\n",
        ),
        (
            "src/board/session_more.rs",
            "use super::session::Session;\nimpl Session {\n    fn again() -> Session {\n        Self::new()\n    }\n}\n",
        ),
    ]);
    assert_eq!(
        uses_of(&repo, "Session.new"),
        "src/board/session_more.rs:4 src/main.rs:3 | src/other.rs:8 / tests - | -",
        "Session::new and Self::new in Session's impl; never Arc::new, Vec::new, \
         a bare new() or Self::new in Other's impl; other.rs names Session with no import"
    );
}

#[test]
fn a_function_is_never_a_step_of_a_path_and_a_format_string_capture_is_a_use() {
    let repo = changed(
        &[
            ("src/hook/command.rs", "pub fn git() -> u32 {\n    1\n}\n"),
            (
                "src/diff.rs",
                "use crate::hook::command::git;\nmod git {\n    pub fn run() {}\n}\nfn f() {\n    git::run();\n    \
                 let n = git();\n    println!(\"{git} {n}\", git = 1);\n    println!(\"{git:?}\");\n}\n",
            ),
        ],
        "src/hook/command.rs",
        "pub fn git() -> u32 {\n    2\n}\n",
    );
    assert_eq!(
        uses_of(&repo, "git"),
        "src/diff.rs:7 src/diff.rs:8 src/diff.rs:9 | - / tests - | -",
        "git::run() is the module; a call and each capture of a format string are uses"
    );
}

#[test]
fn a_call_on_a_value_is_a_use_only_in_a_file_that_names_the_type() {
    let repo = sessions(&[
        (
            "src/hook.rs",
            "use crate::board::session::Session;\nfn on(s: &Session) {\n    s.event();\n}\n",
        ),
        ("src/stats.rs", "fn on(x: &Thing) {\n    x.event();\n}\n"),
    ]);
    assert_eq!(
        uses_of(&repo, "Session.event"),
        "src/hook.rs:3 | - / tests - | -",
        "stats.rs never names Session: its event() is another type's"
    );
}

#[test]
fn a_class_method_in_typescript_is_reached_through_the_class_or_an_instance_of_it() {
    let card = |n: u32| {
        format!(
            "export class Card {{\n  static of() {{ return {n}; }}\n  send() {{ return {n}; }}\n}}\n"
        )
    };
    let repo = changed(
        &[
            ("card.ts", &card(1)),
            (
                "use.ts",
                "import { Card } from './card';\nCard.of();\nnew Card().send();\n",
            ),
            ("mail.ts", "export function go(m) {\n  m.send();\n}\n"),
        ],
        "card.ts",
        &card(2),
    );
    assert_eq!(uses_of(&repo, "Card.of"), "use.ts:2 | - / tests - | -");
    assert_eq!(
        uses_of(&repo, "Card.send"),
        "use.ts:3 | - / tests - | -",
        "mail.ts sends something else"
    );
}

#[test]
fn an_import_through_a_barrel_or_an_alias_makes_a_use_and_none_a_name_only() {
    let repo = changed(
        &[
            (
                "tsconfig.base.json",
                "{\n  // aliases\n  \"compilerOptions\": { \"paths\": { \"@shop/words\": [\"libs/words/src/index.ts\"], \"@shop/*\": [\"libs/*/src/index.ts\"] } }\n}\n",
            ),
            ("libs/words/src/lib/words.ts", WORDS),
            ("libs/words/src/lib/index.ts", "export * from './words';\n"),
            (
                "libs/words/src/index.ts",
                "export { PT, ES } from './lib';\n",
            ),
            ("apps/a.ts", "import { PT } from '@shop/words';\nPT;\n"),
            (
                "apps/b.ts",
                "import { PT } from '../libs/words/src/lib/words.js';\nPT;\n",
            ),
            (
                "apps/c.ts",
                "import * as w from '../libs/words/src';\nw.PT;\n",
            ),
            (
                "apps/d.ts",
                "const lazy = () => import('@shop/words');\nPT;\n",
            ),
            ("apps/e.ts", "import { other } from './elsewhere';\nPT;\n"),
            (
                "apps/f.spec.ts",
                "import { PT } from '@shop/words';\nit('', () => PT);\n",
            ),
        ],
        "libs/words/src/lib/words.ts",
        WORDS_CHANGED,
    );
    assert_eq!(
        uses_of(&repo, "PT"),
        "apps/a.ts:2 apps/b.ts:2 apps/c.ts:2 apps/d.ts:2 | apps/e.ts:2 / tests apps/f.spec.ts:2 | -",
        "an alias, a compiled .js path, a folder's index and a dynamic import all reach \
         words.ts; e.ts imports something else"
    );
}

#[test]
fn the_text_lists_the_uses_then_the_names_only_with_their_counts() {
    let repo = changed(
        &[
            ("words.ts", WORDS),
            ("a.ts", "import { PT } from './words';\nPT;\nPT;\n"),
            ("b.ts", "PT;\n"),
            ("c.ts", "ES;\n"),
        ],
        "words.ts",
        "export const PT = 3;\nexport const ES = 4;\n",
    );
    let text = review_with(&repo, Outliners::code).review("HEAD").unwrap();
    assert!(
        text.starts_with(
            "words.ts\n  \
               1-1  const  PT\n    \
                 used   2: a.ts:2, 3\n    \
                 used by name  1: b.ts:1\n    \
                 tests  none names it\n  \
               2-2  const  ES\n    \
                 used   none through an import\n    \
                 used by name  1: c.ts:1\n    \
                 tests  none names it\n"
        ),
        "{text}"
    );
}

/// TypeScript outlined, but with no grammar to tell code from prose.
struct NoGrammar;

impl Outliner for NoGrammar {
    fn language(&self) -> &'static str {
        TypeScript.language()
    }
    fn supports(&self, path: &str) -> bool {
        TypeScript.supports(path)
    }
    fn outline(&self, source: &str) -> anyhow::Result<Vec<Symbol>> {
        TypeScript.outline(source)
    }
}

#[test]
fn a_language_no_grammar_reads_is_matched_line_by_line_as_names_only() {
    let repo = changed(
        &[
            ("words.ts", WORDS),
            (
                "a.ts",
                "import { PT } from './words';\nconst k = 'PT'; PT;\n// PT\nPT; PT;\nconst PT = 1;\n",
            ),
        ],
        "words.ts",
        WORDS_CHANGED,
    );
    let outliners = || Outliners::new(vec![Box::new(NoGrammar)]);
    let rows = review_with(&repo, outliners).rows("HEAD").unwrap();
    let lines: Vec<(&str, usize)> = rows[0]
        .used
        .by_name
        .iter()
        .map(|p| (p.path.as_str(), p.line))
        .collect();
    assert_eq!(
        lines,
        [("a.ts", 2), ("a.ts", 4), ("a.ts", 5)],
        "as before: the string's line counts, the comment and import lines do not, \
         a line once, its own symbol too; and none is confirmed"
    );
    assert!(rows[0].used.confirmed.is_empty());
}

/// An import that renames the definition is followed no further: the file
/// uses the new name, so the review says where it was renamed and never
/// that the definition is used nowhere else.
#[test]
fn an_import_that_renames_the_definition_is_named_and_never_nowhere_else() {
    let repo = changed(
        &[
            ("shop/helper.py", "def helper():\n    return 1\n"),
            ("app/use.py", "from shop.helper import helper as h\n\nh()\n"),
            (
                "lib/total.ts",
                "export function total() {\n  return 1;\n}\n",
            ),
            (
                "web/cart.ts",
                "import { total as sum } from '../lib/total';\nsum();\n",
            ),
            (
                "web/cart.spec.ts",
                "import { total as t } from '../lib/total';\nt();\n",
            ),
            ("lib/plain.ts", "export function plain() {}\n"),
            ("web/plain.ts", "import { plain } from '../lib/plain';\n"),
        ],
        "shop/helper.py",
        "def helper():\n    return 2\n",
    );
    repo.write(
        "lib/total.ts",
        "export function total() {\n  return 2;\n}\n",
    )
    .write("lib/plain.ts", "export function plain() { return 1; }\n");
    let text = review_with(&repo, Outliners::code).review("HEAD").unwrap();
    for expected in [
        "  1-3  function  total\n    \
           used   none by its own name\n    \
           used imported as  sum in web/cart.ts:1\n    \
           tests  none by its own name\n    \
           tests imported as  t in web/cart.spec.ts:1\n",
        "  1-1  function  plain\n    \
           used   nowhere else\n    \
           tests  none names it\n",
        "  1-2  function  helper\n    \
           used   none by its own name\n    \
           used imported as  h in app/use.py:1\n",
    ] {
        assert!(text.contains(expected), "{expected}\n---\n{text}");
    }
}

/// A name renamed in a file that does not import the definition's module
/// is another symbol's, and `as` outside an import is a cast.
#[test]
fn a_rename_of_another_module_s_name_or_a_cast_is_not_a_rename() {
    let repo = changed(
        &[
            ("lib/total.ts", "export function total() {}\n"),
            (
                "web/cart.ts",
                "import { total as sum } from './other';\nsum();\n",
            ),
            (
                "web/cast.ts",
                "import { total } from '../lib/total';\nconst f = total as unknown;\n",
            ),
        ],
        "lib/total.ts",
        "export function total() { return 1; }\n",
    );
    let text = review_with(&repo, Outliners::code).review("HEAD").unwrap();
    assert!(text.contains("    used   1: web/cast.ts:2 f\n"), "{text}");
    assert!(!text.contains("imported as"), "{text}");
}

/// A module's default export is used under whatever name each import gives
/// it: a call, JSX and a test's import are named as renames, and the
/// definition is never reported as used nowhere. A default import of
/// another module, or of the module by a file that does not reach it, is
/// not one; nor is a named import of a function that is no default.
#[test]
fn a_default_export_is_named_under_each_name_an_import_gives_it() {
    let repo = changed(
        &[
            (
                "src/d1.tsx",
                "export default function widget() {\n  return 1;\n}\n",
            ),
            (
                "src/page.ts",
                "import Widget from './d1';\nimport Helper from './helper';\nWidget();\n",
            ),
            ("src/helper.ts", "export default function helper() {}\n"),
            (
                "src/d2.ts",
                "export default function render() {}\nexport class View {\n  render() {}\n}\n",
            ),
            ("src/screen.ts", "import Draw from './d2';\nDraw();\n"),
            (
                "src/view.tsx",
                "import MyWidget, { x } from './d1';\nconst v = <MyWidget />;\n",
            ),
            ("src/d1.spec.ts", "import W from './d1';\nW();\n"),
            (
                "src/other.ts",
                "import Widget from './lib/d1';\nWidget();\n",
            ),
            (
                "src/cart/index.ts",
                "function cart() {}\nexport default cart;\n",
            ),
            ("src/shop.ts", "import Cart from './cart';\nCart();\n"),
            (
                "src/named.ts",
                "export function named() {}\nexport default 1;\n",
            ),
            ("src/uses.ts", "import N from './named';\nN();\n"),
        ],
        "src/d1.tsx",
        "export default function widget() {\n  return 2;\n}\n",
    );
    repo.write(
        "src/d2.ts",
        "export default function render() {}\nexport class View {\n  render() { return 1; }\n}\n",
    )
    .write(
        "src/cart/index.ts",
        "function cart() { return 1; }\nexport default cart;\n",
    )
    .write(
        "src/named.ts",
        "export function named() { return 1; }\nexport default 1;\n",
    );
    let text = review_with(&repo, Outliners::code).review("HEAD").unwrap();
    for expected in [
        "  1-3  function  widget\n    \
           used   none by its own name\n    \
           used imported as  Widget in src/page.ts:1, MyWidget in src/view.tsx:1\n    \
           tests  none by its own name\n    \
           tests imported as  W in src/d1.spec.ts:1\n",
        "  1-1  function  cart\n    \
           used   1: src/cart/index.ts:2\n    \
           used imported as  Cart in src/shop.ts:1\n",
        "  1-1  function  named\n    \
           used   nowhere else\n",
        "  3-3  method  View.render\n    \
           used   nowhere else\n",
    ] {
        assert!(text.contains(expected), "{expected}\n---\n{text}");
    }
    assert!(!text.contains("other.ts"), "{text}");
    assert!(!text.contains("Helper") && !text.contains("Draw"), "{text}");
}
