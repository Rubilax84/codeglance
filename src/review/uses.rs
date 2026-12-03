//! Where names stand in the code: one pass over every file of code, each
//! line split into identifiers and looked up in the set of names, so the
//! cost is the size of the code, whatever the number of names.

use crate::outline::Symbol;
use crate::outlines::{MAX_PARSE_BYTES, Outlines};
use crate::repo::Repo;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

/// A line that names a definition, and the symbol it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub line: usize,
    /// `Class.method` or `function`; `None` outside every symbol.
    pub within: Option<String>,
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
            found.entry(name.to_owned()).or_default().push(Place {
                path: path.to_owned(),
                line,
                within: within(&symbols, line),
            });
        }
    }
    Ok(found)
}

/// Words of letters, digits, `_` and `$`, as a TypeScript name is spelled.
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
}

/// The innermost symbol around `line`: `Class.member`, or the top one.
fn within(symbols: &[Symbol], line: usize) -> Option<String> {
    let around = |s: &&Symbol| (s.start_line..=s.end_line).contains(&line);
    let top = symbols.iter().find(around)?;
    Some(match top.children.iter().find(around) {
        Some(member) => format!("{}.{}", top.name, member.name),
        None => top.name.clone(),
    })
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
    fn a_line_is_within_its_innermost_symbol() {
        let symbols = [
            symbol("Cart", 1, 10, vec![symbol("add", 3, 5, vec![])]),
            symbol("total", 12, 14, vec![]),
        ];
        assert_eq!(within(&symbols, 4).as_deref(), Some("Cart.add"));
        assert_eq!(within(&symbols, 2).as_deref(), Some("Cart"));
        assert_eq!(within(&symbols, 13).as_deref(), Some("total"));
        assert_eq!(within(&symbols, 11), None);
    }
}
