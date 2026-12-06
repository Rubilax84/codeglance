mod support;

use codeglance::outline::{Go, Outliner, Outliners};
use support::flat_outline;

#[test]
fn supports_go_extension_and_code_outliners() {
    assert_eq!(Go.language(), "go");
    assert!(Go.supports("main.go"));
    assert!(Go.supports("pkg/CART.GO"));
    assert!(!Go.supports("main.rs"));
    assert!(!Go.supports("app.py"));
    assert!(Outliners::code().for_path("main.go").is_some());
}

#[test]
fn functions_and_visibility() {
    let source = "\
package shop

func Load() int {
\treturn 1
}

func helper() {}
";
    assert_eq!(
        flat_outline(&Go, source),
        ["export function Load 3-5", "function helper 7-7"]
    );
}

#[test]
fn methods_strip_pointer_and_type_args_from_receiver() {
    let source = "\
package shop

func (c *Cart) Total() int {
\treturn 0
}

func (c Cart) reset() {}

func (*Cart) Clear() {}

func (b *Box[T]) Get() T {
\tvar zero T
\treturn zero
}
";
    assert_eq!(
        flat_outline(&Go, source),
        [
            "impl Cart 3-5",
            "  export method Total 3-5",
            "impl Cart 7-7",
            "  method reset 7-7",
            "impl Cart 9-9",
            "  export method Clear 9-9",
            "impl Box 11-14",
            "  export method Get 11-14",
        ]
    );
}

#[test]
fn types_structs_interfaces_aliases_and_field_counts() {
    let source = "\
package shop

type Cart struct {
\tsync.Mutex
\titems []int
\tx, y  int
}

type Priced interface {
\tPrice() int
}

type Id string

type (
\talias = int
\tempty struct{}
)
";
    assert_eq!(
        flat_outline(&Go, source),
        [
            "export struct Cart 3-7",
            "export interface Priced 9-11",
            "export type Id 13-13",
            "type alias 16-16",
            "struct empty 17-17",
        ]
    );
    let fields: Vec<(String, usize)> = Go
        .outline(source)
        .unwrap()
        .iter()
        .map(|s| (s.name.clone(), s.fields))
        .collect();
    assert_eq!(
        fields,
        [
            ("Cart".to_owned(), 3),
            ("Priced".to_owned(), 0),
            ("Id".to_owned(), 0),
            ("alias".to_owned(), 0),
            ("empty".to_owned(), 0),
        ]
    );
}

#[test]
fn top_level_consts_and_vars_single_grouped_and_blank() {
    let source = "\
package shop

const Limit = 10
const a, b = 1, 2
const (
\tRed = iota
\t_
\tgreen
)

var Count = 0
var x, y = 1, 2
var (
\tDefaultPort = 8080
\t_           = 0
\tdebug       = false
)
";
    assert_eq!(
        flat_outline(&Go, source),
        [
            "export const Limit 3-3",
            "const a 4-4",
            "const b 4-4",
            "export const Red 6-6",
            "const green 8-8",
            "export static Count 11-11",
            "static x 12-12",
            "static y 12-12",
            "export static DefaultPort 14-14",
            "static debug 16-16",
        ]
    );
}

#[test]
fn syntax_error_gives_what_parsed() {
    let symbols = flat_outline(&Go, "package p\nfunc Good() {}\nfunc Broken( {\n");
    assert_eq!(
        symbols.first().map(String::as_str),
        Some("export function Good 2-2")
    );
    assert!(Go.outline("}}}{{{ func (").is_ok());
}
