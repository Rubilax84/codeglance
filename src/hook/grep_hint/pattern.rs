//! Whether a grep pattern plainly asks where one name is defined: a
//! keyword that declares something, the name, and nothing after it that
//! makes it another question. `fn total(`, `class\s+Cart`, `export const
//! LIMIT =`, `^def parse`; not `Cart` alone (every use), `class Order.*`,
//! `function (\w+)`, `fn a\|fn b` (two names), `the class Cart` (a phrase).
//! Only what a declaration starts with (`export`, `pub(crate)`, `async`)
//! may stand before the keyword.

use crate::outline::SymbolKind;

/// The definition a pattern asks for.
#[derive(Debug, PartialEq, Eq)]
pub struct Wanted {
    pub name: String,
    /// What the keyword declares, as codeglance outlines it.
    pub kinds: &'static [SymbolKind],
}

/// The words that declare a definition in the languages codeglance
/// outlines, and the kinds of what each declares: `fn` in an `impl` is a
/// method, Go's `type X struct` a struct.
const KEYWORDS: &[(&str, &[SymbolKind])] = &[
    ("class", &[SymbolKind::Class]),
    ("interface", &[SymbolKind::Interface]),
    (
        "type",
        &[SymbolKind::Type, SymbolKind::Struct, SymbolKind::Interface],
    ),
    ("enum", &[SymbolKind::Enum]),
    ("function", &[SymbolKind::Function]),
    ("fn", &[SymbolKind::Function, SymbolKind::Method]),
    ("def", &[SymbolKind::Function, SymbolKind::Method]),
    ("func", &[SymbolKind::Function, SymbolKind::Method]),
    ("struct", &[SymbolKind::Struct]),
    ("trait", &[SymbolKind::Trait]),
    ("const", &[SymbolKind::Const]),
    ("static", &[SymbolKind::Static]),
    ("mod", &[SymbolKind::Module]),
];
/// The words a declaration may start with before its keyword.
const MODIFIERS: &[&str] = &[
    "export",
    "default",
    "declare",
    "abstract",
    "async",
    "public",
    "private",
    "protected",
    "pub(crate)",
    "pub(super)",
    "pub",
    "unsafe",
    "extern",
];
/// What stands for a blank in a pattern, each perhaps repeated (`+`, `*`).
const BLANKS: &[&str] = &["[[:space:]]", "\\s", " ", "\t"];
const REPEATS: &[char] = &['+', '*'];
/// What may follow the name: the declaration goes on, or the word ends.
const AFTER_NAME: &[&str] = &[
    "\\b", "\\>", "\\(", "\\s", "(", "<", "{", ":", " ", "\t", "=", "$", ";", ",", "[",
];
/// A choice between patterns, in any dialect: two names, or text.
const CHOICES: &[&str] = &["|", "\\|"];
/// Past it a pattern asks for the value given, not the name.
const ASSIGNMENT: char = '=';

/// The definition `pattern` asks for, or `None` when it asks anything else.
pub fn wanted(pattern: &str) -> Option<Wanted> {
    if CHOICES.iter().any(|bar| pattern.contains(bar)) {
        return None;
    }
    let mut rest = blanks(pattern.strip_prefix('^').unwrap_or(pattern)).0;
    while let Some(after) = word(rest, MODIFIERS).and_then(gap) {
        rest = after;
    }
    let (keyword, after) = KEYWORDS
        .iter()
        .find_map(|(keyword, kinds)| Some((kinds, gap(word(rest, &[keyword])?)?)))?;
    let length = after
        .char_indices()
        .take_while(|(at, c)| c.is_ascii_alphanumeric() || *c == '_' || (*c == '$' && *at == 0))
        .count();
    let (name, tail) = after.split_at(length);
    let starts_well = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$');
    let ends_well = tail.is_empty() || AFTER_NAME.iter().any(|end| tail.starts_with(end));
    let no_value = tail
        .split_once(ASSIGNMENT)
        .is_none_or(|(_, value)| matches!(blanks(value).0, "" | "$"));
    (starts_well && ends_well && no_value).then(|| Wanted {
        name: name.to_owned(),
        kinds: keyword,
    })
}

/// `text` past one of `words`; a gap must follow, so `fnord` is no `fn`.
fn word<'a>(text: &'a str, words: &[&str]) -> Option<&'a str> {
    words.iter().find_map(|word| text.strip_prefix(word))
}

/// `text` past one blank or more.
fn gap(text: &str) -> Option<&str> {
    match blanks(text) {
        (rest, true) => Some(rest),
        (_, false) => None,
    }
}

/// `text` past the blanks it starts with, and whether there were any.
fn blanks(mut text: &str) -> (&str, bool) {
    let mut any = false;
    while let Some(rest) = BLANKS.iter().find_map(|blank| text.strip_prefix(blank)) {
        text = rest.trim_start_matches(REPEATS);
        any = true;
    }
    (text, any)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(pattern: &str) -> Option<String> {
        wanted(pattern).map(|wanted| wanted.name)
    }

    #[test]
    fn a_keyword_and_a_name_ask_for_a_definition() {
        for (pattern, expected) in [
            ("fn total", "total"),
            ("fn total(", "total"),
            ("fn\\s+total\\b", "total"),
            ("^\\s*def parse", "parse"),
            ("class Cart", "Cart"),
            ("class Cart(", "Cart"),
            ("export class CartService {", "CartService"),
            ("export default async function load", "load"),
            ("pub(crate) fn tool_input", "tool_input"),
            ("pub async fn run", "run"),
            ("export const LIMIT =", "LIMIT"),
            ("const LIMIT\\s*=", "LIMIT"),
            ("interface Props<", "Props"),
            ("type Order struct", "Order"),
            ("struct Cart[[:space:]]*{", "Cart"),
            ("enum State$", "State"),
            ("func Handle", "Handle"),
            ("pub static ROOT:", "ROOT"),
            ("mod tests;", "tests"),
            ("class $Store", "$Store"),
        ] {
            assert_eq!(name(pattern).as_deref(), Some(expected), "{pattern}");
        }
    }

    #[test]
    fn anything_else_asks_for_text() {
        for pattern in [
            "Cart",
            "total(",
            "class",
            "class ",
            "the class Cart",
            "fnord total",
            "class Order.*Service",
            "class Cart\\w",
            "function (\\w+)",
            "fn [a-z]+",
            "fn a\\|fn b",
            "fn total\\b\\|fn sum",
            "class Cart |class Basket",
            "class (Cart|Basket)",
            "const store = inject",
            "func (r *Repo) Save",
            "fn 1total",
            "classCart",
            "",
        ] {
            assert_eq!(name(pattern), None, "{pattern}");
        }
    }

    #[test]
    fn the_keyword_names_the_kinds() {
        assert_eq!(
            wanted("fn total").unwrap().kinds,
            [SymbolKind::Function, SymbolKind::Method]
        );
        assert_eq!(wanted("class Cart").unwrap().kinds, [SymbolKind::Class]);
    }
}
