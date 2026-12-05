use codeglance::outline::{Outliner, Rust, Symbol};

/// One line per symbol: `export? #[attr]? kind name start-end (name at N)?`,
/// children indented.
fn flat(source: &str) -> Vec<String> {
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
        if let Some(at) = symbol.name_line {
            line.push_str(&format!(" (name at {at})"));
        }
        out.push(line);
        for child in &symbol.children {
            walk(child, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    for symbol in Rust.outline(source).unwrap() {
        walk(&symbol, 0, &mut out);
    }
    out
}

const CART: &str = r#"use std::fmt;

mod storage;

/// A basket.
#[derive(Debug, Clone)]
pub struct Cart<T> {
    items: Vec<T>,
}

impl<T> Cart<T> {
    pub fn new() -> Self {
        Cart { items: Vec::new() }
    }

    pub(crate) fn total(&self) -> usize {
        self.items.len()
    }
}

impl<T> fmt::Display for Cart<T> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "cart")
    }
}

pub trait Priced {
    type Money;
    const FREE: u32;
    fn price(&self) -> u32;
    fn doubled(&self) -> u32 {
        self.price() * 2
    }
}

pub enum Size { Small, Large }
pub union Bits { a: u32, b: f32 }
pub type Id = u64;
pub const LIMIT: usize = 10;
static mut COUNT: u32 = 0;
pub(crate) fn helper() {}

macro_rules! square {
    ($x:expr) => { $x * $x };
}
"#;

#[test]
fn items_impls_and_traits_are_outlined_with_their_methods() {
    assert_eq!(
        flat(CART),
        [
            "export #[derive(Debug, Clone)] struct Cart 6-9 (name at 7)",
            "impl Cart 11-19",
            "  export method new 12-14",
            "  method total 16-18",
            "impl fmt::Display for Cart 21-25",
            "  method fmt 22-24",
            "export trait Priced 27-34",
            "  type Money 28-28",
            "  const FREE 29-29",
            "  method price 30-30",
            "  method doubled 31-33",
            "export enum Size 36-36",
            "export struct Bits 37-37",
            "export type Id 38-38",
            "export const LIMIT 39-39",
            "static COUNT 40-40",
            "function helper 41-41",
            "macro square 43-45",
        ],
        "`use` and `mod storage;` are no definitions; pub(crate) is not public"
    );
}

#[test]
fn an_inline_module_holds_its_items_and_its_attributes_mark_its_tests() {
    let source = "\
pub mod shop {
    pub fn open() {}
    mod inner {
        fn deep() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // a note between
    #[should_panic]
    fn fails() {}

    fn helper() {}
}
";
    assert_eq!(
        flat(source),
        [
            "export mod shop 1-6",
            "  export function open 2-2",
            "  mod inner 3-5",
            "    function deep 4-4",
            "#[cfg(test)] mod tests 8-18 (name at 9)",
            "  #[test] #[should_panic] function fails 12-15 (name at 15)",
            "  function helper 17-17",
        ],
        "a comment keeps the attributes with their item; they do not pass to the next"
    );
    let symbols = Rust.outline(source).unwrap();
    let tests = &symbols[1];
    assert!(tests.is_test());
    assert!(tests.children[0].is_test());
    assert!(!tests.children[1].is_test());
    assert!(!symbols[0].is_test());
}

#[test]
fn a_test_is_told_by_its_attribute() {
    let source = "\
#[tokio::test]
async fn runs() {}
#[cfg(unix)]
fn unix_only() {}
#[test]
fn plain() {}
";
    let symbols = Rust.outline(source).unwrap();
    let tests: Vec<bool> = symbols.iter().map(Symbol::is_test).collect();
    assert_eq!(tests, [true, false, true]);
}

#[test]
fn a_long_or_multi_line_attribute_is_shown_on_one_line_and_cut() {
    let source = "\
#[derive(
    Debug,
    Clone,
)]
struct A;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct B;
";
    assert_eq!(
        flat(source),
        [
            "#[derive( Debug, Clone, )] struct A 1-5 (name at 5)",
            "#[derive(Debug, Clone, Copy, PartialEq,… struct B 6-7 (name at 7)",
        ]
    );
}

#[test]
fn an_impl_is_named_by_its_own_type_without_arguments_or_path() {
    let source = "\
impl<'a> crate::shop::Cart<'a> {}
impl From<u32> for Id {}
impl Drop for shop::Basket<u8> {}
";
    assert_eq!(
        flat(source),
        [
            "impl Cart 1-1",
            "impl From<u32> for Id 2-2",
            "impl Drop for Basket 3-3",
        ]
    );
}

#[test]
fn a_file_with_a_syntax_error_gives_what_parsed() {
    let symbols = flat("fn good() {}\nfn broken( {\n");
    assert_eq!(
        symbols.first().map(String::as_str),
        Some("function good 1-1")
    );
    assert!(Rust.outline("}}}{{{ <<< ::: @@@").is_ok());
}

/// The named fields of each struct; a tuple or unit struct names none,
/// and nothing else has fields. Rust injects nothing: no deps.
#[test]
fn a_struct_counts_its_named_fields() {
    let source = "pub struct Cart {\n    #[serde(default)]\n    items: Vec<u32>,\n    // a note\n    pub owner: String,\n}\n\
                  struct Pair(u32, u32);\n\
                  struct Unit;\n\
                  enum Size { Small, Large }\n\
                  impl Cart { fn total(&self) -> u32 { 0 } }\n";
    let fields: Vec<(String, usize)> = Rust
        .outline(source)
        .unwrap()
        .iter()
        .map(|s| (s.name.clone(), s.fields))
        .collect();
    assert_eq!(
        fields,
        [
            ("Cart".to_owned(), 2),
            ("Pair".to_owned(), 0),
            ("Unit".to_owned(), 0),
            ("Size".to_owned(), 0),
            ("Cart".to_owned(), 0),
        ]
    );
    let outline = Rust.outline(source).unwrap();
    assert!(outline.iter().all(|s| s.deps == 0));
}
