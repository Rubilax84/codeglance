//! The name a grep pattern looks for the definition of: a keyword that
//! declares something, then a name and nothing after it that could make
//! it the start of a longer one. `class OrdersService`, `fn\s+total(`,
//! `export const LIMIT\b`; not `class Order.*Service`, `function (\w+)`,
//! `class (Cart|Basket)`. A pattern that names no single definition gives
//! `None`; one that reads as a declaration by chance (`the type of`) names
//! a definition nothing has, which the guard finds and lets go.

/// The words that declare a definition, in the languages codeglance reads.
const KEYWORDS: &[&str] = &[
    "class",
    "interface",
    "type",
    "enum",
    "function",
    "fn",
    "struct",
    "trait",
    "const",
    "static",
    "impl",
    "mod",
];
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

pub fn defined_name(pattern: &str) -> Option<String> {
    let text = cleaned(pattern)?;
    let words = identifiers(&text);
    words.windows(2).find_map(|pair| {
        let ((_, keyword_end, keyword), (start, end, name)) = (pair[0], pair[1]);
        let gap = &text[keyword_end..start];
        let after = text[end..].chars().next();
        let declares = KEYWORDS.contains(&keyword)
            && gap.chars().all(|c| GAP.contains(&c))
            && !KEYWORDS.contains(&name)
            && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && after.is_none_or(|c| AFTER_NAME.contains(&c));
        declares.then(|| name.to_owned())
    })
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

    #[test]
    fn a_keyword_then_a_name_is_a_definition_looked_for() {
        let cases = [
            ("class OrdersService", "OrdersService"),
            ("export class OrdersService {", "OrdersService"),
            (r"fn\s+total(", "total"),
            (r"export const LIMIT\b", "LIMIT"),
            ("pub(crate) fn total", "total"),
            ("const enum Size", "Size"),
            ("export default class Cart", "Cart"),
            ("interface Props<T>", "Props"),
            ("type Id =", "Id"),
            (r"^\s*struct Cart$", "Cart"),
            ("impl Display for Cart", "Display"),
            ("function  save(", "save"),
            ("class _Private:", "_Private"),
            (r#"class Cart""#, "Cart"),
            ("trait Priced;", "Priced"),
            ("static  COUNT,", "COUNT"),
            (r"mod\ tests", "tests"),
            ("interface\\s*Props", "Props"),
            ("the type of", "of"),
        ];
        for (pattern, name) in cases {
            assert_eq!(defined_name(pattern).as_deref(), Some(name), "{pattern}");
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
        ] {
            assert_eq!(defined_name(pattern), None, "{pattern}");
        }
    }
}
