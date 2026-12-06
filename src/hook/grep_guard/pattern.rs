//! The definition a grep pattern looks for: a keyword that declares
//! something, then a name and nothing after it that could make it the
//! start of a longer one. `class OrdersService`, `fn\s+total(`,
//! `export const LIMIT\b`; not `class Order.*Service`, `function (\w+)`,
//! `class (Cart|Basket)`, nor `const store = inject`, which looks for what
//! is assigned, nor `the class Cart`, a phrase: before the keyword only
//! what declarations start with (`export`, `pub(crate)`, `async`) may
//! stand. An alternation is spread into its choices, and it looks for one
//! definition when each choice looks for the same name:
//! `export (function|const) total`, `class Cart\|interface Cart`. A
//! pattern that names no single definition gives `None`. The keyword also
//! names the kinds the definition may be, so `fn total` is answered by a
//! function or a method, not by a field of that name.

use crate::outline::SymbolKind;

/// A definition a pattern looks for.
#[derive(Debug, PartialEq, Eq)]
pub struct Wanted {
    pub name: String,
    /// What the keywords declare, as codeglance outlines it.
    pub kinds: Vec<SymbolKind>,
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

/// The most patterns an alternation is spread into: past it, the pattern
/// is taken to name more than one thing.
const MOST_CHOICES: usize = 16;
/// What makes the group before it repeat or not be there: a group of
/// choices so marked is not spread.
const QUANTIFIERS: &[char] = &['?', '*', '+', '{'];

pub fn wanted(pattern: &str) -> Option<Wanted> {
    let mut found: Option<Wanted> = None;
    for choice in choices(pattern)? {
        let one = wanted_one(&choice)?;
        match &mut found {
            None => found = Some(one),
            Some(all) if all.name == one.name => {
                for kind in one.kinds {
                    if !all.kinds.contains(&kind) {
                        all.kinds.push(kind);
                    }
                }
            }
            Some(_) => return None,
        }
    }
    found
}

/// The patterns `pattern` stands for, its alternations spread (`|` and
/// `\|`, at the top or in a group, `(...)` or `\(...\)`); a group with
/// no choice in it is kept as it is written. `None` for a group of choices
/// repeated or made optional, for a `)` that closes nothing, or for more
/// than `MOST_CHOICES` patterns.
fn choices(pattern: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = pattern.chars().collect();
    let (spread, end) = alternation(&chars, 0)?;
    (end == chars.len()).then_some(spread)
}

/// The choices of the alternation from `at` up to the end or the close of
/// its group, and where it stopped.
fn alternation(chars: &[char], mut at: usize) -> Option<(Vec<String>, usize)> {
    let mut all = Vec::new();
    loop {
        let (branch, next) = sequence(chars, at)?;
        all.extend(branch);
        if all.len() > MOST_CHOICES {
            return None;
        }
        match (chars.get(next), chars.get(next + 1)) {
            (Some('|'), _) => at = next + 1,
            (Some('\\'), Some('|')) => at = next + 2,
            _ => return Some((all, next)),
        }
    }
}

/// The patterns of one choice from `at`, up to a `|`, the close of its
/// group or the end, and where it stopped.
fn sequence(chars: &[char], mut at: usize) -> Option<(Vec<String>, usize)> {
    let mut spread = vec![String::new()];
    let push = |spread: &mut Vec<String>, text: &str| {
        spread.iter_mut().for_each(|pattern| pattern.push_str(text));
    };
    while let Some(&c) = chars.get(at) {
        let escaped = chars.get(at + 1).copied().filter(|_| c == '\\');
        let opens = match (c, escaped) {
            ('|' | ')', _) | (_, Some('|' | ')')) => return Some((spread, at)),
            ('(', _) => Some(at + 1),
            (_, Some('(')) => Some(at + 2),
            _ => None,
        };
        if let Some(inside) = opens {
            let (inner, close) = alternation(chars, inside)?;
            let after = match (chars.get(close), chars.get(close + 1)) {
                (Some(')'), _) => Some(close + 1),
                (Some('\\'), Some(')')) => Some(close + 2),
                _ => None,
            };
            match (inner.as_slice(), after) {
                ([one], Some(after)) => {
                    push(&mut spread, &format!("({one})"));
                    at = after;
                }
                ([one], None) => {
                    push(&mut spread, &format!("({one}"));
                    at = close;
                }
                (_, Some(after)) if !chars.get(after).is_some_and(|c| QUANTIFIERS.contains(c)) => {
                    if spread.len() * inner.len() > MOST_CHOICES {
                        return None;
                    }
                    spread = spread
                        .iter()
                        .flat_map(|before| {
                            inner.iter().map(move |choice| format!("{before}{choice}"))
                        })
                        .collect();
                    at = after;
                }
                _ => return None,
            }
            continue;
        }
        let end = match (c, escaped) {
            ('[', _) => chars[at + 1..]
                .iter()
                .position(|&inner| inner == ']')
                .map_or(chars.len(), |close| at + 1 + close + 1),
            (_, Some(_)) => at + 2,
            _ => at + 1,
        };
        push(&mut spread, &chars[at..end].iter().collect::<String>());
        at = end;
    }
    Some((spread, at))
}

/// The definition one pattern without alternations looks for.
fn wanted_one(pattern: &str) -> Option<Wanted> {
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
            kinds: kinds.to_vec(),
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
    fn an_alternation_spreads_into_the_patterns_it_stands_for() {
        let cases: [(&str, &[&str]); 14] = [
            ("a|b", &["a", "b"]),
            (r"a\|b", &["a", "b"]),
            ("x(a|b)y", &["xay", "xby"]),
            (r"x\(a\|b\)y", &["xay", "xby"]),
            ("(a|b)(c|d)", &["ac", "ad", "bc", "bd"]),
            ("((a|b)|c)d", &["ad", "bd", "cd"]),
            ("(a)b", &["(a)b"]),
            ("(a)?b", &["(a)?b"]),
            ("a(b", &["a(b"]),
            ("a(b|c)", &["ab", "ac"]),
            ("a[|]b|c", &["a[|]b", "c"]),
            ("a[|", &["a[|"]),
            (r"a\.b|c", &[r"a\.b", "c"]),
            ("", &[""]),
        ];
        for (pattern, want) in cases {
            let want: Vec<String> = want.iter().map(|one| (*one).to_owned()).collect();
            assert_eq!(choices(pattern), Some(want), "{pattern}");
        }
        for pattern in [
            "(a|b)?c", "(a|b)*c", "(a|b)+c", "(a|b){2}", "a)", "(a|b", "x\\(a|b",
        ] {
            assert_eq!(choices(pattern), None, "{pattern}");
        }
        let sixteen = "(a|b|c|d)(e|f|g|h)";
        assert_eq!(choices(sixteen).map(|all| all.len()), Some(MOST_CHOICES));
        assert_eq!(
            choices(&format!("{sixteen}(i|j)")),
            None,
            "past MOST_CHOICES"
        );
        assert_eq!(
            choices(&format!("{sixteen}|z")),
            None,
            "past it at the top too"
        );
    }

    #[test]
    fn choices_that_look_for_one_name_look_for_it_as_each_keyword_says() {
        let cases = [
            (
                "export (function|const) total",
                &[SymbolKind::Function, SymbolKind::Const][..],
            ),
            (
                r"class Cart\|interface Cart",
                &[SymbolKind::Class, SymbolKind::Interface],
            ),
            (
                "(class|interface) Cart",
                &[SymbolKind::Class, SymbolKind::Interface],
            ),
            (
                r"\(class\|interface\) Cart",
                &[SymbolKind::Class, SymbolKind::Interface],
            ),
            (
                r"export function save\|export const save",
                &[SymbolKind::Function, SymbolKind::Const],
            ),
            (
                "fn total|fn total",
                &[SymbolKind::Function, SymbolKind::Method],
            ),
            ("^(export )?(async )?function save", &[SymbolKind::Function]),
            (
                "(fn|static) total",
                &[SymbolKind::Function, SymbolKind::Method, SymbolKind::Static],
            ),
        ];
        for (pattern, kinds) in cases {
            let wanted = wanted(pattern).expect(pattern);
            assert_eq!(wanted.kinds, kinds, "{pattern}");
        }
        for pattern in [
            "(class|interface)? Cart",
            "class Cart|",
            "class Cart)",
            "class Cart|Cart",
            "class Cart|class Basket",
            "(class|subclass) Cart",
            "(class|interface|type|enum|struct|trait) (Cart|Cart|Cart)",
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
            assert_eq!(
                wanted(pattern).map(|w| w.kinds).as_deref(),
                Some(kinds),
                "{pattern}"
            );
        }
    }
}
