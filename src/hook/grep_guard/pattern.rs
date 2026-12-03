//! The definition a grep pattern looks for: a keyword that declares
//! something, then a name and nothing after it that could make it the
//! start of a longer one. `class OrdersService`, `fn\s+total(`,
//! `export const LIMIT\b`; not `class Order.*Service`, `function (\w+)`,
//! `class (Cart|Basket)`, nor `const store = inject`, which looks for what
//! is assigned, nor `the class Cart`, a phrase: before the keyword only
//! what declarations start with (`export`, `pub(crate)`, `async`) may
//! stand. A pattern that names no single definition gives `None`. The
//! keyword also names the kinds the definition may be, so `fn total` is
//! answered by a function or a method, not by a field of that name.

use crate::outline::SymbolKind;

/// A definition a pattern looks for.
#[derive(Debug, PartialEq, Eq)]
pub struct Wanted {
    pub name: String,
    /// What the keyword declares, as codeglance outlines it.
    pub kinds: &'static [SymbolKind],
}

/// The words that declare a definition, in the languages codeglance reads,
/// and the kinds of what each declares: `fn` in an impl is a method, a
/// TypeScript `static` is one too.
const KEYWORDS: &[(&str, &[SymbolKind])] = &[
    ("class", &[SymbolKind::Class]),
    ("interface", &[SymbolKind::Interface]),
    ("type", &[SymbolKind::Type]),
    ("enum", &[SymbolKind::Enum]),
    ("function", &[SymbolKind::Function]),
    ("fn", &[SymbolKind::Function, SymbolKind::Method]),
    ("struct", &[SymbolKind::Struct]),
    ("trait", &[SymbolKind::Trait]),
    ("const", &[SymbolKind::Const]),
    ("static", &[SymbolKind::Static, SymbolKind::Method]),
    ("impl", &[SymbolKind::Impl]),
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
    "override",
    "pub",
    "crate",
    "super",
    "unsafe",
    "extern",
];
/// Past it a pattern looks for the value given, not the name.
const ASSIGNMENT: char = '=';
/// Escapes that stand for a blank or a word boundary in a pattern.
const BLANK_ESCAPES: &str = "sSbBwWdD<>";
/// A bracket expression, `[A-Z]`, stands for one character of a set.
const ONE_CHARACTER: char = '.';
/// What may stand between the keyword and the name: blanks and the
/// repetition of a blank (`\s+`, ` *`).
const GAP: &[char] = &[' ', '+', '*'];
/// What may come right after the name: the pattern ends there, or the
/// declaration goes on as declarations do.
const AFTER_NAME: &[char] = &[' ', '(', '{', '<', ':', ';', '=', ',', '$', '"', '\''];

pub fn wanted(pattern: &str) -> Option<Wanted> {
    let text = cleaned(pattern)?;
    let words = identifiers(&text);
    words.windows(2).enumerate().find_map(|(at, pair)| {
        let ((_, keyword_end, keyword), (start, end, name)) = (pair[0], pair[1]);
        let kinds = keywords(keyword)?;
        let starts_a_declaration = words[..at]
            .iter()
            .all(|(_, _, word)| keywords(word).is_some() || MODIFIERS.contains(word));
        let gap = &text[keyword_end..start];
        let after = &text[end..];
        let declares = starts_a_declaration
            && gap.chars().all(|c| GAP.contains(&c))
            && keywords(name).is_none()
            && !MODIFIERS.contains(&name)
            && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && after.chars().next().is_none_or(|c| AFTER_NAME.contains(&c))
            && !assigns(after);
        declares.then(|| Wanted {
            name: name.to_owned(),
            kinds,
        })
    })
}

fn keywords(word: &str) -> Option<&'static [SymbolKind]> {
    KEYWORDS
        .iter()
        .find(|(keyword, _)| *keyword == word)
        .map(|(_, kinds)| *kinds)
}

/// Whether what follows the name goes on past `=` to a value.
fn assigns(after: &str) -> bool {
    after
        .split_once(ASSIGNMENT)
        .is_some_and(|(_, value)| !identifiers(value).is_empty())
}

/// The pattern with blank escapes as blanks, another escaped character as
/// itself and a bracket expression as `.`, the one character it stands for; `None` for an alternation,
/// which names more than one thing.
fn cleaned(pattern: &str) -> Option<String> {
    let mut text = String::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '|' => return None,
            '\\' => match chars.next()? {
                '|' => return None,
                escaped if BLANK_ESCAPES.contains(escaped) => text.push(' '),
                escaped => text.push(escaped),
            },
            '[' => {
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                }
                text.push(ONE_CHARACTER);
            }
            _ => text.push(c),
        }
    }
    Some(text)
}

/// The words of letters, digits and `_` in `text`, each with where it
/// starts and ends.
fn identifiers(text: &str) -> Vec<(usize, usize, &str)> {
    let mut words = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        let inside = c.is_ascii_alphanumeric() || c == '_';
        match (inside, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                words.push((from, at, &text[from..at]));
                start = None;
            }
            _ => {}
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name_of(pattern: &str) -> Option<String> {
        wanted(pattern).map(|wanted| wanted.name)
    }

    #[test]
    fn a_keyword_then_a_name_is_a_definition_looked_for() {
        let cases = [
            ("class OrdersService", "OrdersService"),
            ("export class OrdersService {", "OrdersService"),
            (r"fn\s+total(", "total"),
            (r"export const LIMIT\b", "LIMIT"),
            ("pub(crate) fn total", "total"),
            ("pub(super) unsafe fn total", "total"),
            ("export declare abstract class Cart", "Cart"),
            ("export async function save", "save"),
            ("protected static create(", "create"),
            ("public static create(", "create"),
            ("private static create(", "create"),
            ("extern fn total", "total"),
            ("export const enum Size", "Size"),
            ("const enum Size", "Size"),
            ("export default class Cart", "Cart"),
            ("interface Props<T>", "Props"),
            ("type Id =", "Id"),
            ("type Id = ;", "Id"),
            ("const save = (", "save"),
            (r"^\s*struct Cart$", "Cart"),
            ("impl Display for Cart", "Display"),
            ("function  save(", "save"),
            ("class _Private:", "_Private"),
            (r#"class Cart""#, "Cart"),
            ("trait Priced;", "Priced"),
            ("static  COUNT,", "COUNT"),
            (r"mod\ tests", "tests"),
            ("interface\\s*Props", "Props"),
        ];
        for (pattern, name) in cases {
            assert_eq!(name_of(pattern).as_deref(), Some(name), "{pattern}");
        }
    }

    #[test]
    fn a_pattern_that_names_no_single_definition_gives_none() {
        for pattern in [
            "OrdersService",
            "class",
            "class Order.*Service",
            r"function (\w+)",
            "class (Cart|Basket)",
            r"class Cart\|Basket",
            "fn total|class Cart",
            r"fn total\|class Cart",
            "class [A-Z]",
            "class [A-Z]+Service",
            "subclass Cart",
            "class 2d",
            "classCart",
            "class Cart.",
            "class Cart?",
            r"class \(Cart",
            "fn total[",
            "type -",
            "class Cart[A-Z]",
            "",
            "trailing \\",
            "const store = inject",
            "type Id = string",
            "const save = (x) =>",
            "the type of",
            "the class Cart",
            "see class Cart",
            "static override create(",
        ] {
            assert_eq!(wanted(pattern), None, "{pattern}");
        }
    }

    #[test]
    fn the_keyword_names_the_kinds_the_definition_may_be() {
        let cases = [
            ("class Cart", &[SymbolKind::Class][..]),
            ("type Id", &[SymbolKind::Type]),
            ("fn total", &[SymbolKind::Function, SymbolKind::Method]),
            ("static create(", &[SymbolKind::Static, SymbolKind::Method]),
            ("mod tests", &[SymbolKind::Module]),
            ("impl Cart", &[SymbolKind::Impl]),
            ("export const LIMIT", &[SymbolKind::Const]),
        ];
        for (pattern, kinds) in cases {
            assert_eq!(wanted(pattern).map(|w| w.kinds), Some(kinds), "{pattern}");
        }
    }
}
