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
