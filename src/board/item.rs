//! One thing a claim names: a file, a folder (`src/`), a task, or a
//! symbol of a file as the outline names it (`src/cart.ts#Cart.total`,
//! `src/lib.rs#Parser.parse`). Two agents in different functions of one
//! file then claim apart; a folder's claim meets everything under it.

use super::claim_path::FOLDER_MARK;
use anyhow::{Result, bail};
use std::path::Path;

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
    /// text before the last `#` names a file and the text after it is a
    /// symbol a claim may name; anything else (`task #12`,
    /// `src/C#/Program.cs`, `docs/notes#v2.md`) is a name as given.
    pub fn of(name: &'a str) -> Item<'a> {
        match file_and_symbol(name) {
            Some((path, symbol)) if is_symbol(symbol) => Item {
                path,
                symbol: Some(symbol),
            },
            _ => Item {
                path: name,
                symbol: None,
            },
        }
    }

    /// Whether a claim of `self` takes in `path`: it names that path, or
    /// is a folder's (`src/`) and `path` is under it.
    pub fn covers(&self, path: &str) -> bool {
        self.path == path || (self.path.ends_with(FOLDER_MARK) && path.starts_with(self.path))
    }

    /// Whether two claims meet, by their names alone: in one file, and one
    /// of them names it whole, or both the same symbol, or one holds the
    /// other (`Cart` holds `Cart.total`); or one is a folder's, holding
    /// the other.
    pub fn meets(&self, other: &Item) -> bool {
        match self.path == other.path {
            true => match (self.symbol, other.symbol) {
                (Some(one), Some(two)) => holds(one, two) || holds(two, one),
                _ => true,
            },
            false => self.covers(other.path) || other.covers(self.path),
        }
    }

    /// Whether a release naming `self` ends the claim of `claimed`: the
    /// same name, the whole file of a symbol, or a folder holding it.
    pub fn releases(&self, claimed: &Item) -> bool {
        self.covers(claimed.path) && (self.symbol.is_none() || self.symbol == claimed.symbol)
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

/// `name` split as a claim may give it: the file and, after the last `#`,
/// a symbol checked; refused when it names a symbol a claim may not name.
/// Text after the `#` that goes on into folders is a path (`src/C#/a.cs`).
pub fn split(name: &str) -> Result<(&str, Option<&str>)> {
    match file_and_symbol(name) {
        Some((path, symbol)) if !symbol.contains('/') => {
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

/// How a path from the home directory starts (`~/`, `~user/`).
pub(super) const HOME_MARK: char = '~';

/// Whether `name` is a task's name rather than a path from `root`: it has a
/// blank, as no file a claim names does (`file_and_symbol`), it is no
/// file's `#Symbol`, and it does not start as a path does: from `~`, or in
/// something there under `root` (`/`, `.` and `..` always are, as an empty,
/// `.` or `..` first part). `fix #12 in ../../victim` is a task;
/// `../My File.md` and `My Dir/../../a.rs` are paths.
pub fn is_task(root: &Path, name: &str) -> bool {
    let first = name.split('/').next().unwrap_or(name);
    has_blank(name)
        && file_and_symbol(name).is_none()
        && !first.starts_with(HOME_MARK)
        && root.join(first).symlink_metadata().is_err()
}

fn has_blank(text: &str) -> bool {
    text.chars().any(char::is_whitespace)
}

/// `name` cut at its last `#`, when the text before it names a file: no
/// blank in it, and its last part has an extension.
fn file_and_symbol(name: &str) -> Option<(&str, &str)> {
    let (path, symbol) = name.rsplit_once(SYMBOL_MARK)?;
    let file = path.rsplit('/').next().unwrap_or(path);
    let extension = file.rsplit_once('.').map(|(_, extension)| extension);
    let is_file = !has_blank(path)
        && extension
            .is_some_and(|ext| !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric()));
    is_file.then_some((path, symbol))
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
        for whole in [
            "src/a.ts",
            "task #12",
            "#12",
            "a.rs#",
            "a.rs#x y",
            "src/C#/Program.cs",
            "docs/notes#v2.md",
            "Makefile#all",
            "v2.#draft",
            "docs/a.md#old/x.md",
        ] {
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
        for path in [
            "src/C#/Program.cs",
            "docs/notes#v2.md",
            "docs/a.md#old/x.md",
            "a.ts#a#b",
            "a b.ts#x",
        ] {
            assert_eq!(split(path).unwrap(), (path, None), "{path}");
        }
        assert_eq!(
            split("src/C#/Cart.cs#Cart.Total").unwrap(),
            ("src/C#/Cart.cs", Some("Cart.Total")),
            "the symbol follows the last `#`"
        );
        for bad in ["a.ts#", "a.ts#Cart total", "a.ts#Cart-total"] {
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
    fn a_folder_s_claim_meets_and_releases_everything_under_it() {
        let meets = |a, b| Item::of(a).meets(&Item::of(b));
        assert!(meets("src/", "src/a.ts"));
        assert!(meets("src/a.ts#Cart.total", "src/"));
        assert!(meets("src/", "src/deep/b.ts"));
        assert!(meets("src/", "src/deep/"));
        assert!(meets("src/", "src/"));
        assert!(!meets("src/", "srcs/a.ts"), "another folder");
        assert!(!meets("src", "src/a.ts"), "no folder: a file or a task");
        assert!(!meets("src/a.ts", "src/b.ts"));
        assert!(Item::of("src/").covers("src/a.ts"));
        assert!(!Item::of("src/a.ts").covers("src/a.ts.bak"));
        let releases = |a, b| Item::of(a).releases(&Item::of(b));
        assert!(releases("src/", "src/a.ts"));
        assert!(releases("src/", "src/a.ts#Cart"));
        assert!(!releases("src/a.ts", "src/"), "a file ends no folder");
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
