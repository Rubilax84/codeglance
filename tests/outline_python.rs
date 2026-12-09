mod support;

use codeglance::outline::{Outliner, Outliners, Python};
use support::flat_outline;

#[test]
fn supports_python_and_stub_extensions_and_code_outliners() {
    assert_eq!(Python.language(), "python");
    assert!(Python.supports("app.py"));
    assert!(Python.supports("types.pyi"));
    assert!(Python.supports("src/MOD.PY"));
    assert!(!Python.supports("main.rs"));
    assert!(!Python.supports("main.go"));
    let code = Outliners::code();
    assert!(code.for_path("app.py").is_some());
    assert!(code.for_path("types.pyi").is_some());
}

#[test]
fn top_level_functions_async_and_visibility() {
    let source = "\
def load():
    return 1

async def fetch():
    return 2

def _helper():
    pass

async def _internal():
    pass
";
    assert_eq!(
        flat_outline(&Python, source),
        [
            "export function load 1-2",
            "export function fetch 4-5",
            "function _helper 7-8",
            "function _internal 10-11",
        ]
    );
}

#[test]
fn class_methods_visibility_and_decorators() {
    let source = "\
@dataclass
class Cart:
    def __init__(self):
        self.items = []

    @property
    def total(self):
        return len(self.items)

    @staticmethod
    def empty():
        return Cart()

    def _reset(self):
        self.items.clear()
";
    assert_eq!(
        flat_outline(&Python, source),
        [
            "export @dataclass class Cart 1-15 (name at 2)",
            "  method __init__ 3-4",
            "  export @property method total 6-8 (name at 7)",
            "  export @staticmethod method empty 10-12 (name at 11)",
            "  method _reset 14-15",
        ]
    );
}

#[test]
fn decorators_are_joined_collapsed_and_cut() {
    let source = "\
@first
@second(
    a=1,
    b=2,
)
def multi():
    pass

@very_long_decorator_name_with_many_arguments(alpha=1, beta=2)
class LongDec:
    pass
";
    assert_eq!(
        flat_outline(&Python, source),
        [
            "export @first @second( a=1, b=2, ) function multi 1-7 (name at 6)",
            "export @very_long_decorator_name_with_many_argu… class LongDec 9-11 (name at 10)",
        ]
    );
}

#[test]
fn module_level_upper_case_constants_only() {
    let source = "\
LIMIT = 10
HTTP2_PORT: int = 8080
MAX_SIZE: int
_PRIVATE_KEY = \"k\"
plain = 1
MixedCase = 2
_ = 3
obj.ATTR = 4
";
    assert_eq!(
        flat_outline(&Python, source),
        [
            "export const LIMIT 1-1",
            "export const HTTP2_PORT 2-2",
            "export const MAX_SIZE 3-3",
            "const _PRIVATE_KEY 4-4",
        ]
    );
}

#[test]
fn nested_functions_inside_functions_and_methods_are_skipped() {
    let source = "\
def outer():
    def inner():
        pass
    return inner

class Box:
    def run(self):
        def step():
            pass
        return step
";
    assert_eq!(
        flat_outline(&Python, source),
        [
            "export function outer 1-4",
            "export class Box 6-10",
            "  export method run 7-10",
        ]
    );
}

#[test]
fn syntax_error_gives_what_parsed() {
    let symbols = flat_outline(&Python, "def good():\n    return 1\ndef broken(:\n");
    assert_eq!(
        symbols.first().map(String::as_str),
        Some("export function good 1-2")
    );
    assert!(Python.outline("def ::: ((( )))").is_ok());
}

#[test]
fn a_class_in_a_class_and_definitions_under_if_try_and_with_are_outlined() {
    let source = "\
class Outer:
    class Inner:
        def m(self): pass
    @dataclass
    class Data:
        pass
    if FAST:
        def quick(self): pass
if TYPE_CHECKING:
    LIMIT = 1
elif OTHER:
    def other(): pass
else:
    class Fallback: pass
try:
    def tried(): pass
except ImportError:
    def caught(): pass
finally:
    def last(): pass
with lock:
    def held(): pass
for x in y:
    def looped(): pass
";
    assert_eq!(
        flat_outline(&Python, source),
        [
            "export class Outer 1-8",
            "  export class Inner 2-3",
            "    export method m 3-3",
            "  export @dataclass class Data 4-6 (name at 5)",
            "  export method quick 8-8",
            "export const LIMIT 10-10",
            "export function other 12-12",
            "export class Fallback 14-14",
            "export function tried 16-16",
            "export function caught 18-18",
            "export function last 20-20",
            "export function held 22-22",
        ]
    );
}

#[test]
fn classes_and_blocks_nested_past_the_limit_are_outlined_down_to_it() {
    use codeglance::nesting::MOST_NESTED;
    let nested = |open: &str, n: usize| {
        (0..n)
            .map(|level| format!("{}{open}\n", "    ".repeat(level)))
            .collect::<String>()
            + &"    ".repeat(n)
            + "pass\n"
    };
    let levels = |source: String| support::depth(&Python.outline(&source).unwrap());
    assert_eq!(levels(nested("class A:", 3)), 3);
    assert_eq!(levels(nested("class A:", MOST_NESTED + 1)), MOST_NESTED + 1);
    assert_eq!(levels(nested("class A:", MOST_NESTED + 5)), MOST_NESTED + 1);
    let under_ifs = nested("if x:", MOST_NESTED + 5) + "def f(): pass\n";
    assert_eq!(levels(under_ifs), 1, "the def after the ifs");
    let deep_def = nested("if x:", MOST_NESTED) + &"    ".repeat(MOST_NESTED) + "def f(): pass\n";
    assert_eq!(levels(deep_def), 1, "at the limit");
    let too_deep =
        nested("if x:", MOST_NESTED + 1) + &"    ".repeat(MOST_NESTED + 1) + "def f(): pass\n";
    assert_eq!(levels(too_deep), 0, "past it");
}

/// `def`s nested deeper than the parser follows: it gives a tree of errors,
/// with one nested `def` deep inside whole. The outermost definitions are
/// kept, each to the next, and none nested inside is listed as top-level.
#[test]
fn past_the_parser_s_nesting_the_outer_definitions_are_kept() {
    let mut source = String::from("@cache\ndef first():\n    pass\n\n");
    for level in 0..900 {
        source.push_str(&format!("{}def f{level}():\n", " ".repeat(level)));
    }
    source.push_str(&format!("{}pass\n", " ".repeat(900)));
    source.push_str("def after():\n    pass\n\nclass Late:\n    def m(self):\n        pass\n");
    assert_eq!(
        flat_outline(&Python, &source),
        [
            "export @cache function first 1-3 (name at 2)",
            "export function f0 5-905",
            "export function after 906-907",
            "export class Late 909-911",
            "  export method m 910-911",
        ]
    );
}

/// The last definition left in pieces runs to the file's last line.
#[test]
fn a_definition_past_the_parser_s_nesting_ends_on_the_last_line() {
    let mut source = String::new();
    for level in 0..900 {
        source.push_str(&format!("{}def f{level}():\n", " ".repeat(level)));
    }
    source.push_str(&format!("{}pass\n", " ".repeat(900)));
    assert_eq!(flat_outline(&Python, &source), ["export function f0 1-901"]);
    let unended = source.trim_end();
    assert_eq!(flat_outline(&Python, unended), ["export function f0 1-901"]);
}

/// A broken file the parser still reads as a module is outlined as before.
#[test]
fn a_file_the_parser_reads_has_no_recovered_definitions() {
    let source = "def ok():\n    pass\n\ndef broken(:\n    pass\n";
    let outline = flat_outline(&Python, source);
    assert!(
        outline.contains(&"export function ok 1-2".to_owned()),
        "{outline:?}"
    );
}
