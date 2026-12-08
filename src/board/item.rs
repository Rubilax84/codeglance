//! One thing a claim names: a file, a task, or a symbol of a file as the
//! outline names it (`src/cart.ts#Cart.total`, `src/lib.rs#Parser.parse`).
//! Two agents in different functions of one file then claim apart.

use anyhow::{Result, bail};

/// What stands between a file and its symbol.
pub const SYMBOL_MARK: char = '#';
/// The longest symbol a claim names.
pub const SYMBOL_CHARS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item<'a> {
    /// The file, or the task's name.
    pub path: &'a str,
    /// The symbol of the file, when only that is claimed.
    pub symbol: Option<&'a str>,
}

impl<'a> Item<'a> {
    /// `name` as the board keeps it: `path#Symbol` is a symbol when the
    /// path has no blank and the symbol is one a claim may name; anything
    /// else (`task #12`) is a name as given.
    pub fn of(name: &'a str) -> Item<'a> {
        match name.split_once(SYMBOL_MARK) {
            Some((path, symbol)) if is_path(path) && is_symbol(symbol) => Item {
                path,
                symbol: Some(symbol),
            },
            _ => Item {
                path: name,
                symbol: None,
            },
        }
    }

    /// Whether two claims meet, by their names alone: in one file, and one
    /// of them names it whole, or both the same symbol, or one holds the
    /// other (`Cart` holds `Cart.total`).
    pub fn meets(&self, other: &Item) -> bool {
        self.path == other.path
            && match (self.symbol, other.symbol) {
                (Some(one), Some(two)) => holds(one, two) || holds(two, one),
                _ => true,
            }
    }

    /// Whether a release naming `self` ends the claim of `claimed`: the
    /// same name, or the whole file of a symbol.
    pub fn releases(&self, claimed: &Item) -> bool {
        self.path == claimed.path && (self.symbol.is_none() || self.symbol == claimed.symbol)
    }
}

/// Whether any of the `claimed` names meets `name` (`Item::meets`).
pub fn meets_any(claimed: &[String], name: &str) -> bool {
    let name = Item::of(name);
    claimed.iter().any(|item| Item::of(item).meets(&name))
}

/// Whether any of the names a release gives ends the claim of `claimed`.
pub fn released_by(named: &[String], claimed: &str) -> bool {
    let claimed = Item::of(claimed);
    named.iter().any(|item| Item::of(item).releases(&claimed))
}

/// `name` split as a claim may give it: the path and, after `#`, a symbol
/// checked; refused when it names a symbol a claim may not name.
pub fn split(name: &str) -> Result<(&str, Option<&str>)> {
    match name.split_once(SYMBOL_MARK) {
        Some((path, symbol)) if is_path(path) => {
            if !is_symbol(symbol) {
                bail!(
                    "{name}: a symbol after `{SYMBOL_MARK}` is letters, digits and `_ . : $`, \
                     at most {SYMBOL_CHARS} (`src/cart.ts{SYMBOL_MARK}Cart.total`)"
                );
            }
            Ok((path, Some(symbol)))
        }
        _ => Ok((name, None)),
    }
}

fn is_path(path: &str) -> bool {
    !path.is_empty() && !path.chars().any(char::is_whitespace)
}

fn is_symbol(symbol: &str) -> bool {
    !symbol.is_empty()
        && symbol.len() <= SYMBOL_CHARS
        && symbol
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '$'))
}

/// Whether `outer` is `inner` or holds it as a member.
fn holds(outer: &str, inner: &str) -> bool {
    inner
        .strip_prefix(outer)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.') || rest.starts_with("::"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_a_symbol_is_read_as_one_and_anything_else_as_given() {
        assert_eq!(
            Item::of("src/a.ts#Cart.total"),
            Item {
                path: "src/a.ts",
                symbol: Some("Cart.total")
            }
        );
        assert_eq!(
            Item::of("src/lib.rs#Parser::parse").symbol,
            Some("Parser::parse")
        );
        for whole in ["src/a.ts", "task #12", "#12", "a.rs#", "a.rs#x y"] {
            assert_eq!(
                Item::of(whole),
                Item {
                    path: whole,
                    symbol: None
                },
                "{whole}"
            );
        }
    }

    #[test]
    fn a_symbol_a_claim_may_not_name_is_refused_and_a_task_name_is_not_a_symbol() {
        assert_eq!(
            split("a.ts#Cart.$x_1").unwrap(),
            ("a.ts", Some("Cart.$x_1"))
        );
        assert_eq!(
            split("task #12 in parser").unwrap(),
            ("task #12 in parser", None)
        );
        assert_eq!(split("#12").unwrap(), ("#12", None));
        for bad in ["a.ts#", "a.ts#Cart total", "a.ts#Cart/total", "a.ts#a#b"] {
            assert!(split(bad).is_err(), "{bad}");
        }
        let longest = format!("a.ts#{}", "x".repeat(SYMBOL_CHARS));
        assert!(split(&longest).is_ok());
        assert!(split(&format!("{longest}x")).is_err());
    }

    #[test]
    fn claims_meet_in_one_file_unless_both_name_symbols_apart() {
        let meets = |a, b| Item::of(a).meets(&Item::of(b));
        assert!(meets("a.ts", "a.ts#Cart.total"));
        assert!(meets("a.ts#Cart.total", "a.ts"));
        assert!(meets("a.ts#Cart.total", "a.ts#Cart.total"));
        assert!(meets("a.ts#Cart", "a.ts#Cart.total"));
        assert!(meets("a.rs#Parser::parse", "a.rs#Parser"));
        assert!(!meets("a.ts#Cart.total", "a.ts#Cart.add"));
        assert!(!meets("a.ts#Cart", "a.ts#Carts"));
        assert!(!meets("a.ts", "b.ts"));
    }

    #[test]
    fn a_list_of_names_meets_or_releases_when_any_of_it_does() {
        let names = |given: &[&str]| given.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(meets_any(&names(&["b.ts", "a.ts#Cart"]), "a.ts#Cart.total"));
        assert!(!meets_any(
            &names(&["b.ts", "a.ts#Cart.add"]),
            "a.ts#Cart.total"
        ));
        assert!(released_by(&names(&["b.ts", "a.ts"]), "a.ts#Cart.total"));
        assert!(!released_by(&names(&["a.ts#Cart.add"]), "a.ts#Cart.total"));
    }

    #[test]
    fn a_release_of_a_file_ends_its_symbols_and_of_a_symbol_only_that() {
        let releases = |a, b| Item::of(a).releases(&Item::of(b));
        assert!(releases("a.ts", "a.ts#Cart.total"));
        assert!(releases("a.ts", "a.ts"));
        assert!(releases("a.ts#Cart.total", "a.ts#Cart.total"));
        assert!(!releases("a.ts#Cart.total", "a.ts"));
        assert!(!releases("a.ts#Cart.total", "a.ts#Cart.add"));
        assert!(!releases("b.ts", "a.ts#Cart.total"));
    }
}
