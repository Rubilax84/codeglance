//! The definitions a grep pattern looks for: a keyword that declares
//! something, then a name and nothing after it that could make it the
//! start of a longer one. `class OrdersService`, `fn\s+total(`,
//! `export const LIMIT\b`; not `class Order.*Service`, `function (\w+)`,
//! nor `const store = inject`, which looks for what is assigned, nor
//! `the class Cart`, a phrase: before the keyword only what declarations
//! start with (`export`, `pub(crate)`, `async`) may stand.
//!
//! An alternation is spread into its choices, as the program's dialect
//! writes them (`\|` in grep's basic expressions, `|` with `-E`, in
//! ripgrep and ag, none in a fixed string), and so is each `-e` pattern.
//! The pattern looks for definitions when every choice looks for one, of
//! one name or of several: `export (function|const) total`,
//! `class Cart\|interface Cart`, `fn a\|fn b`, each listed once. A choice
//! that is no definition, more than `MOST_CHOICES` choices or groups
//! nested past `MOST_NESTED` give `None`. The keyword also names the kinds
//! the definition may be, so `fn total` is answered by a function or a
//! method, not by a field of that name.
//!
//! A pattern that ends at the name (`class Order`) also matches the longer
//! names that start with it (`class OrderService`): the definition it
//! looks for is `open`. One that closes the name (`class Order\b`,
//! `fn total(`, a blank after it) looks for that name alone.

use crate::nesting::MOST_NESTED;
use crate::outline::SymbolKind;

/// A definition a pattern looks for.
#[derive(Debug, PartialEq, Eq)]
pub struct Wanted {
    pub name: String,
    /// What the keywords declare, as codeglance outlines it.
    pub kinds: Vec<SymbolKind>,
    /// Whether the pattern ends at the name, so a longer name that starts
    /// with it matches too.
    pub open: bool,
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
/// Escapes that stand for a blank, a character that ends a word or a
/// word boundary in a pattern.
const BLANK_ESCAPES: &str = "sbW<>";
/// Escapes that may stand for a letter or a digit: one more character of
/// the name (`\w`), not its end.
const WORD_ESCAPES: &str = "SBwdD";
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

/// How a program reads its pattern. In a basic regular expression (grep's
/// own) `\|` is a choice and `\(` a group, `|` and `(` plain characters;
/// in an extended one (`grep -E`, ripgrep, ag) the other way round; a
/// fixed string (`-F`) is all plain characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Basic,
    Extended,
    Fixed,
}

/// What a dialect writes as a choice, an opening and a closing of a
/// group, and what makes the group before it repeat or not be there.
struct Syntax {
    bar: &'static str,
    open: &'static str,
    close: &'static str,
    quantifiers: &'static [&'static str],
}

const BASIC: Syntax = Syntax {
    bar: "\\|",
    open: "\\(",
    close: "\\)",
    quantifiers: &["*", "\\?", "\\+", "\\{"],
};
const EXTENDED: Syntax = Syntax {
    bar: "|",
    open: "(",
    close: ")",
    quantifiers: &["?", "*", "+", "{"],
};

/// The definitions the patterns look for, one for each name; `None` unless
/// every choice of each looks for one.
pub fn wanted(patterns: &[String], dialect: Dialect) -> Option<Vec<Wanted>> {
    let mut found: Vec<Wanted> = Vec::new();
    let mut all = Vec::new();
    for pattern in patterns {
        all.extend(choices(pattern, dialect)?);
        if all.len() > MOST_CHOICES {
            return None;
        }
    }
    for choice in all {
        let one = match dialect {
            Dialect::Fixed => declared(&choice)?,
            _ => wanted_one(&choice)?,
        };
        match found.iter_mut().find(|all| all.name == one.name) {
            Some(all) => {
                all.open |= one.open;
                let new = one
                    .kinds
                    .into_iter()
                    .filter(|kind| !all.kinds.contains(kind));
                all.kinds.extend(new.collect::<Vec<_>>());
            }
            None => found.push(one),
        }
    }
    Some(found)
}

/// The patterns `pattern` stands for, its alternations spread (at the top
/// or in a group); a group with no choice in it is kept as it is written.
/// `None` for a group of choices repeated or made optional, for a close
/// that opens nothing, for more than `MOST_CHOICES` patterns or groups
/// nested past `MOST_NESTED`. A fixed string stands for itself.
fn choices(pattern: &str, dialect: Dialect) -> Option<Vec<String>> {
    let syntax = match dialect {
        Dialect::Basic => &BASIC,
        Dialect::Extended => &EXTENDED,
        Dialect::Fixed => return Some(vec![pattern.to_owned()]),
    };
    let chars: Vec<char> = pattern.chars().collect();
    let (spread, end) = alternation(syntax, &chars, 0, 0)?;
    (end == chars.len()).then_some(spread)
}

/// Whether `token` is written at `at`.
fn at_token(chars: &[char], at: usize, token: &str) -> bool {
    token
        .chars()
        .enumerate()
        .all(|(i, c)| chars.get(at + i) == Some(&c))
}

/// The choices of the alternation from `at` up to the end or the close of
/// its group, and where it stopped.
fn alternation(
    syntax: &Syntax,
    chars: &[char],
    mut at: usize,
    depth: usize,
) -> Option<(Vec<String>, usize)> {
    // Groups nested past it are no definition looked for.
    if depth > MOST_NESTED {
        return None;
    }
    let mut all = Vec::new();
    loop {
        let (branch, next) = sequence(syntax, chars, at, depth)?;
        all.extend(branch);
        if all.len() > MOST_CHOICES {
            return None;
        }
        match at_token(chars, next, syntax.bar) {
            true => at = next + syntax.bar.len(),
            false => return Some((all, next)),
        }
    }
}

/// The patterns of one choice from `at`, up to a choice, the close of its
/// group or the end, and where it stopped.
fn sequence(
    syntax: &Syntax,
    chars: &[char],
    mut at: usize,
    depth: usize,
) -> Option<(Vec<String>, usize)> {
    let mut spread = vec![String::new()];
    let push = |spread: &mut Vec<String>, text: &str| {
        spread.iter_mut().for_each(|pattern| pattern.push_str(text));
    };
    while at < chars.len() {
        if at_token(chars, at, syntax.bar) || at_token(chars, at, syntax.close) {
            return Some((spread, at));
        }
        if at_token(chars, at, syntax.open) {
            let inside = at + syntax.open.len();
            let (inner, close) = alternation(syntax, chars, inside, depth + 1)?;
            let after = at_token(chars, close, syntax.close).then(|| close + syntax.close.len());
            match (inner.as_slice(), after) {
                ([one], Some(after)) => {
                    push(&mut spread, &format!("({one})"));
                    at = after;
                }
                ([one], None) => {
                    push(&mut spread, &format!("({one}"));
                    at = close;
                }
                (_, Some(after))
                    if !syntax.quantifiers.iter().any(|q| at_token(chars, after, q)) =>
                {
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
        let end = match chars[at] {
            '[' => chars[at + 1..]
                .iter()
                .position(|&inner| inner == ']')
                .map_or(chars.len(), |close| at + 1 + close + 1),
            '\\' if at + 1 < chars.len() => at + 2,
            _ => at + 1,
        };
        push(&mut spread, &chars[at..end].iter().collect::<String>());
        at = end;
    }
    Some((spread, at))
}

/// The definition one pattern without alternations looks for.
fn wanted_one(pattern: &str) -> Option<Wanted> {
    declared(&cleaned(pattern)?)
}

/// The definition `text`, read as plain characters, declares.
fn declared(text: &str) -> Option<Wanted> {
    let words = identifiers(text);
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
            open: after.is_empty(),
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

/// The pattern with blank escapes as blanks, an escape that may be a
/// letter and a bracket expression as `.`, the one character each stands
/// for, and another escaped character as itself; `None` for a bar, which
/// may name more than one thing.
fn cleaned(pattern: &str) -> Option<String> {
    let mut text = String::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '|' => return None,
            '\\' => match chars.next()? {
                '|' => return None,
                escaped if BLANK_ESCAPES.contains(escaped) => text.push(' '),
                escaped if WORD_ESCAPES.contains(escaped) => text.push(ONE_CHARACTER),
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
    use Dialect::{Basic, Extended, Fixed};

    fn wanted_in(pattern: &str, dialect: Dialect) -> Option<Vec<Wanted>> {
        wanted(&[pattern.to_owned()], dialect)
    }

    /// The one name `pattern` looks for, the same in both regular dialects.
    fn name_of(pattern: &str) -> Option<String> {
        let names: Vec<Option<String>> = [Basic, Extended]
            .map(|dialect| match wanted_in(pattern, dialect)?.as_slice() {
                [one] => Some(one.name.clone()),
                _ => None,
            })
            .into();
        assert_eq!(names[0], names[1], "{pattern}");
        names[0].clone()
    }

    fn names_of(pattern: &str, dialect: Dialect) -> Option<Vec<String>> {
        wanted_in(pattern, dialect).map(|all| all.into_iter().map(|one| one.name).collect())
    }

    fn strings(all: &[&str]) -> Vec<String> {
        all.iter().map(|one| (*one).to_owned()).collect()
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
            r"class Cart\|Basket",
            "fn total|Cart",
            r"fn total\|Cart",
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
            for dialect in [Basic, Extended, Fixed] {
                assert_eq!(wanted_in(pattern, dialect), None, "{pattern} {dialect:?}");
            }
        }
    }

    #[test]
    fn choices_that_look_for_different_names_look_for_each() {
        let cases: [(&str, Dialect, &[&str]); 8] = [
            (
                r"fn tool_input\|fn input_text",
                Basic,
                &["tool_input", "input_text"],
            ),
            ("fn (a|b)", Extended, &["a", "b"]),
            (r"fn \(a\|b\)", Basic, &["a", "b"]),
            ("fn a|fn b", Extended, &["a", "b"]),
            ("fn a|fn b|fn a", Extended, &["a", "b"]),
            ("class Cart|interface Basket", Extended, &["Cart", "Basket"]),
            (
                "class Cart|fn total|class Cart",
                Extended,
                &["Cart", "total"],
            ),
            (
                "(class|interface) (Cart|Basket)",
                Extended,
                &["Cart", "Basket"],
            ),
        ];
        for (pattern, dialect, names) in cases {
            assert_eq!(
                names_of(pattern, dialect),
                Some(strings(names)),
                "{pattern}"
            );
        }
        let both = wanted_in("class Cart|interface Cart|fn total", Extended).expect("three");
        assert_eq!(both.len(), 2, "a name is listed once");
        assert_eq!(both[0].kinds, [SymbolKind::Class, SymbolKind::Interface]);
    }

    /// `|` in a basic expression and `\|` in an extended one are the
    /// character itself, which no definition holds; a fixed string has no
    /// choice, group or escape at all.
    #[test]
    fn each_dialect_reads_its_own_choices_and_nothing_else() {
        for (pattern, dialect) in [
            ("fn a|fn b", Basic),
            ("(class|interface) Cart", Basic),
            (r"fn a\|fn b", Extended),
            (r"\(class\|interface\) Cart", Extended),
            ("fn a|fn b", Fixed),
            (r"fn a\|fn b", Fixed),
            (r"fn\s+total", Fixed),
            ("(class|interface) Cart", Fixed),
        ] {
            assert_eq!(wanted_in(pattern, dialect), None, "{pattern} {dialect:?}");
        }
        assert_eq!(names_of("class Inner", Fixed), Some(strings(&["Inner"])));
        assert_eq!(
            names_of("pub(crate) fn total(", Fixed),
            Some(strings(&["total"]))
        );
        let each = |dialect| wanted(&strings(&["fn a", "fn b"]), dialect);
        for dialect in [Basic, Extended, Fixed] {
            let names: Vec<String> = each(dialect).unwrap().into_iter().map(|w| w.name).collect();
            assert_eq!(names, ["a", "b"], "one for each -e: {dialect:?}");
        }
        assert_eq!(wanted(&strings(&["fn a", "text"]), Basic), None);
        let many: Vec<String> = (0..=MOST_CHOICES).map(|n| format!("fn a{n}")).collect();
        assert_eq!(wanted(&many, Fixed), None, "past MOST_CHOICES between them");
        assert!(wanted(&many[..MOST_CHOICES], Fixed).is_some());
    }

    #[test]
    fn one_choice_that_is_text_or_a_class_of_characters_leaves_the_pattern_alone() {
        for pattern in [
            "fn a|text",
            "fn a|b",
            "fn a|",
            "|fn a",
            "fn a|fn",
            "fn a|class",
            "fn a|const x = 1",
            "fn a[|]",
            "fn a[|]b",
            "fn [a|b]",
            "fn a\\\\|b",
            "fn a|(fn)?",
            "fn a|fn b.",
        ] {
            assert_eq!(wanted_in(pattern, Extended), None, "{pattern}");
            let basic = pattern.replace('|', "\\|").replace("\\\\\\|", "\\\\|");
            assert_eq!(wanted_in(&basic, Basic), None, "{basic}");
        }
    }

    #[test]
    fn an_alternation_spreads_into_the_patterns_it_stands_for() {
        let cases: [(&str, Dialect, &[&str]); 17] = [
            ("a|b", Extended, &["a", "b"]),
            (r"a\|b", Basic, &["a", "b"]),
            ("x(a|b)y", Extended, &["xay", "xby"]),
            (r"x\(a\|b\)y", Basic, &["xay", "xby"]),
            ("(a|b)(c|d)", Extended, &["ac", "ad", "bc", "bd"]),
            ("((a|b)|c)d", Extended, &["ad", "bd", "cd"]),
            ("(a)b", Extended, &["(a)b"]),
            ("(a)?b", Extended, &["(a)?b"]),
            ("a(b", Extended, &["a(b"]),
            ("a(b|c)", Extended, &["ab", "ac"]),
            ("a[|]b|c", Extended, &["a[|]b", "c"]),
            ("a[|", Extended, &["a[|"]),
            (r"a\.b|c", Extended, &[r"a\.b", "c"]),
            ("", Extended, &[""]),
            (r"x\(a|b", Extended, &[r"x\(a", "b"]),
            ("x(a|b)y", Basic, &["x(a|b)y"]),
            (r"x\(a|b", Basic, &["x(a|b"]),
        ];
        for (pattern, dialect, want) in cases {
            assert_eq!(choices(pattern, dialect), Some(strings(want)), "{pattern}");
        }
        for (pattern, dialect) in [
            ("(a|b)?c", Extended),
            ("(a|b)*c", Extended),
            ("(a|b)+c", Extended),
            ("(a|b){2}", Extended),
            ("a)", Extended),
            ("(a|b", Extended),
            (r"\(a\|b\)*c", Basic),
            (r"\(a\|b\)\?c", Basic),
            (r"\(a\|b\)\{2\}", Basic),
            (r"a\)", Basic),
        ] {
            assert_eq!(choices(pattern, dialect), None, "{pattern}");
        }
        let sixteen = "(a|b|c|d)(e|f|g|h)";
        assert_eq!(
            choices(sixteen, Extended).map(|all| all.len()),
            Some(MOST_CHOICES)
        );
        let past = format!("{sixteen}(i|j)");
        assert_eq!(choices(&past, Extended), None, "past MOST_CHOICES");
        let top = format!("{sixteen}|z");
        assert_eq!(choices(&top, Extended), None, "past it at the top too");
    }

    /// Groups opened inside one another past `MOST_NESTED` end the parse
    /// before the stack does, in both regular dialects.
    #[test]
    fn groups_nested_past_the_limit_give_none() {
        let nested = |depth: usize, open: &str, close: &str| {
            format!("class {}A{}", open.repeat(depth), close.repeat(depth))
        };
        assert!(choices(&nested(MOST_NESTED, "(", ")"), Extended).is_some());
        assert_eq!(choices(&nested(MOST_NESTED + 1, "(", ")"), Extended), None);
        assert_eq!(choices(&nested(MOST_NESTED + 1, r"\(", r"\)"), Basic), None);
        let deep = || {
            assert_eq!(choices(&"(".repeat(50_000), Extended), None);
            assert_eq!(choices(&r"\(".repeat(50_000), Basic), None);
        };
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(deep)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn choices_that_look_for_one_name_look_for_it_as_each_keyword_says() {
        let cases = [
            (
                "export (function|const) total",
                Extended,
                &[SymbolKind::Function, SymbolKind::Const][..],
            ),
            (
                r"class Cart\|interface Cart",
                Basic,
                &[SymbolKind::Class, SymbolKind::Interface],
            ),
            (
                "(class|interface) Cart",
                Extended,
                &[SymbolKind::Class, SymbolKind::Interface],
            ),
            (
                r"\(class\|interface\) Cart",
                Basic,
                &[SymbolKind::Class, SymbolKind::Interface],
            ),
            (
                r"export function save\|export const save",
                Basic,
                &[SymbolKind::Function, SymbolKind::Const],
            ),
            (
                "fn total|fn total",
                Extended,
                &[SymbolKind::Function, SymbolKind::Method],
            ),
            (
                "^(export )?(async )?function save",
                Extended,
                &[SymbolKind::Function],
            ),
            (
                "(fn|static) total",
                Extended,
                &[SymbolKind::Function, SymbolKind::Method, SymbolKind::Static],
            ),
        ];
        for (pattern, dialect, kinds) in cases {
            let all = wanted_in(pattern, dialect).expect(pattern);
            assert_eq!(all.len(), 1, "{pattern}");
            assert_eq!(all[0].kinds, kinds, "{pattern}");
        }
        for pattern in [
            "(class|interface)? Cart",
            "class Cart|",
            "class Cart)",
            "class Cart|Cart",
            "(class|subclass) Cart",
            "(class|interface|type|enum|struct|trait) (Cart|Cart|Cart)",
        ] {
            assert_eq!(wanted_in(pattern, Extended), None, "{pattern}");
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
            for dialect in [Basic, Extended, Fixed] {
                let found = wanted_in(pattern, dialect).map(|w| w[0].kinds.clone());
                assert_eq!(found.as_deref(), Some(kinds), "{pattern}");
            }
        }
    }

    #[test]
    fn a_pattern_that_ends_at_the_name_also_looks_for_longer_names() {
        let open = |pattern: &str, dialect: Dialect| {
            wanted_in(pattern, dialect)
                .map(|all| all.iter().map(|one| one.open).collect::<Vec<_>>())
        };
        for pattern in ["class Order", r"fn\s+total", "export class Order"] {
            assert_eq!(open(pattern, Extended), Some(vec![true]), "{pattern}");
        }
        assert_eq!(open("class Order", Fixed), Some(vec![true]));
        for pattern in [
            r"class Order\b",
            "fn total(",
            "class Order ",
            r"class Order\>",
            "class Order$",
        ] {
            assert_eq!(open(pattern, Extended), Some(vec![false]), "{pattern}");
        }
        assert_eq!(open("class Order {", Fixed), Some(vec![false]));
        assert_eq!(
            open(r"class Cart\b|interface Cart", Extended),
            Some(vec![true]),
            "one choice open is enough"
        );
        assert_eq!(
            open(r"class Cart\b|class Cart(", Extended),
            Some(vec![false])
        );
    }

    #[test]
    fn an_escape_that_may_be_a_letter_goes_on_with_the_name() {
        for pattern in [
            r"fn tot\w",
            r"fn total\S",
            r"class Cart\d",
            r"class Cart\B",
            r"fn total\D",
        ] {
            assert_eq!(name_of(pattern), None, "{pattern}");
        }
        for pattern in [r"fn total\s", r"fn total\W", r"fn total\b"] {
            assert_eq!(name_of(pattern).as_deref(), Some("total"), "{pattern}");
        }
    }
}
