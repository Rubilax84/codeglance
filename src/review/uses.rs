//! Where names stand in the code: one pass over every file of code, each
//! line split into identifiers and looked up in the set of names, so the
//! cost is the size of the code, whatever the number of names.

use crate::outline::Symbol;
use crate::outlines::{MAX_PARSE_BYTES, Outlines};
use crate::repo::Repo;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

/// What starts a Rust line that brings a name in rather than uses it.
const RUST_USES: &[&str] = &["use ", "mod "];

/// A line that names a definition, and the symbol it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub line: usize,
    /// `Class.method` or `function`; `None` outside every symbol.
    pub within: Option<String>,
    /// In a test the file holds: a Rust `#[test]` or `#[cfg(test)]` module.
    pub in_test: bool,
}

/// Each of `names` with the lines it stands on, a line once per name;
/// comment lines are left out, and a generated file past
/// `MAX_PARSE_BYTES` too, as the outlines leave it.
pub fn find(
    repo: &Repo,
    outlines: &Outlines,
    names: &BTreeSet<&str>,
) -> Result<BTreeMap<String, Vec<Place>>> {
    let mut found: BTreeMap<String, Vec<Place>> = BTreeMap::new();
    if names.is_empty() {
        return Ok(found);
    }
    let code = repo
        .files()
        .map(|(path, _)| path)
        .filter(|path| outlines.defines(path));
    for path in code {
        let Ok(bytes) = repo.read(path) else {
            continue;
        };
        if bytes.len() > MAX_PARSE_BYTES {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut here: Vec<(&str, usize)> = Vec::new();
        for (at, line) in text.lines().enumerate() {
            if is_comment(line) || is_import(line) {
                continue;
            }
            let mut named: Vec<&str> = identifiers(line).filter(|w| names.contains(w)).collect();
            named.sort_unstable();
            named.dedup();
            here.extend(named.into_iter().map(|name| (name, at + 1)));
        }
        if here.is_empty() {
            continue;
        }
        let symbols = outlines.of(repo, path)?.symbols;
        for (name, line) in here {
            let (within, in_test) = within(&symbols, line);
            found.entry(name.to_owned()).or_default().push(Place {
                path: path.to_owned(),
                line,
                within,
                in_test,
            });
        }
    }
    Ok(found)
}

/// Words of letters, digits, `_` and `$`, as a TypeScript or Rust name is
/// spelled.
fn identifiers(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .filter(|word| !word.is_empty())
}

fn is_comment(line: &str) -> bool {
    let text = line.trim_start();
    text.starts_with("//") || text.starts_with("/*") || text.starts_with('*')
}

/// An import names what the file uses; the use is further down. An
/// import over several lines still counts its names, one per line.
fn is_import(line: &str) -> bool {
    let text = line.trim_start();
    text.starts_with("import ")
        || text.starts_with("import{")
        || (text.starts_with("export") && text.contains(" from "))
        || is_rust_use(text)
}

/// `use a::b;` or `mod cart;`, alone or after a `pub`, `pub(crate)`.
fn is_rust_use(text: &str) -> bool {
    let rest = match text.split_once(' ') {
        Some((visibility, rest)) if visibility.starts_with("pub") => rest,
        _ => text,
    };
    RUST_USES.iter().any(|keyword| rest.starts_with(keyword))
}

/// The innermost symbol around `line` (`Class.member`, or the top one),
/// and whether either of them is a test.
fn within(symbols: &[Symbol], line: usize) -> (Option<String>, bool) {
    let around = |s: &&Symbol| (s.start_line..=s.end_line).contains(&line);
    let Some(top) = symbols.iter().find(around) else {
        return (None, false);
    };
    match top.children.iter().find(around) {
        Some(member) => (
            Some(format!("{}.{}", top.name, member.name)),
            top.is_test() || member.is_test(),
        ),
        None => (Some(top.name.clone()), top.is_test()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::SymbolKind;

    fn symbol(name: &str, start_line: usize, end_line: usize, children: Vec<Symbol>) -> Symbol {
        Symbol {
            kind: SymbolKind::Class,
            name: name.into(),
            exported: false,
            decorator: None,
            start_line,
            end_line,
            name_line: None,
            children,
            fields: 0,
            deps: 0,
        }
    }

    #[test]
    fn an_identifier_is_a_whole_word_of_a_name_s_characters() {
        let words: Vec<&str> = identifiers("this.$save(_order, saveOrder2) // x").collect();
        assert_eq!(words, ["this", "$save", "_order", "saveOrder2", "x"]);
    }

    #[test]
    fn a_comment_line_is_one_that_starts_as_a_comment() {
        for comment in ["// save()", "  /* save */", "   * save"] {
            assert!(is_comment(comment), "{comment}");
        }
        assert!(!is_comment("save(); // trailing"));
    }

    #[test]
    fn an_import_or_a_re_export_on_one_line_is_no_use() {
        for import in [
            "import { save } from './save';",
            "  import{save} from './save';",
            "export { save } from './save';",
            "export * from './save';",
        ] {
            assert!(is_import(import), "{import}");
        }
        for code in [
            "important(save);",
            "export const save = () => from;",
            "export function save() {}",
        ] {
            assert!(!is_import(code), "{code}");
        }
    }

    #[test]
    fn a_rust_use_or_module_line_is_no_use() {
        for import in [
            "use crate::cart::save;",
            "  pub use cart::save;",
            "pub(crate) use cart::{save, load};",
            "mod save;",
            "pub mod save;",
            "pub(super) mod save {",
        ] {
            assert!(is_import(import), "{import}");
        }
        for code in [
            "use_save(x);",
            "reuse(save);",
            "pub fn used(save: Save) {}",
            "pub fn model() -> Save {",
            "modify(save);",
            "let save = 1;",
        ] {
            assert!(!is_import(code), "{code}");
        }
    }

    fn tagged(mut symbol: Symbol, attribute: &str) -> Symbol {
        symbol.decorator = Some(attribute.into());
        symbol
    }

    #[test]
    fn a_line_is_within_its_innermost_symbol_and_a_test_when_either_is_one() {
        let symbols = [
            symbol("Cart", 1, 10, vec![symbol("add", 3, 5, vec![])]),
            symbol("total", 12, 14, vec![]),
            tagged(
                symbol("tests", 20, 30, vec![symbol("helper", 22, 24, vec![])]),
                "#[cfg(test)]",
            ),
            symbol(
                "checks",
                40,
                50,
                vec![
                    tagged(symbol("adds", 42, 44, vec![]), "#[test]"),
                    symbol("plain", 46, 48, vec![]),
                ],
            ),
        ];
        let at = |line| {
            let (name, test) = within(&symbols, line);
            (name.unwrap_or_default(), test)
        };
        assert_eq!(at(4), ("Cart.add".into(), false));
        assert_eq!(at(2), ("Cart".into(), false));
        assert_eq!(at(13), ("total".into(), false));
        assert_eq!(within(&symbols, 11), (None, false));
        assert_eq!(at(21), ("tests".into(), true), "the module itself");
        assert_eq!(
            at(23),
            ("tests.helper".into(), true),
            "a helper in a test module"
        );
        assert_eq!(at(43), ("checks.adds".into(), true), "a test function");
        assert_eq!(at(47), ("checks.plain".into(), false));
        assert_eq!(at(41), ("checks".into(), false));
    }
}
