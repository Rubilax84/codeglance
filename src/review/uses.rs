//! Where names stand in the code: one pass over every file of code, each
//! line split into identifiers and looked up in the set of names, so the
//! cost is the size of the code, whatever the number of names. A file a
//! name stands in is then read by its grammar's regions (cached by blob):
//! a name in a comment or a string is no use, one in an import brings it
//! in. A file no grammar reads is matched line by line, as before, and
//! every place in it is a name only.

use super::access::{Access, access};
use super::alias::renamed;
use super::by_lines;
use super::default_import::{DefaultImport, default_import};
use crate::outline::{Symbol, SymbolKind};
use crate::outlines::Outlines;
use crate::regions::{CodeRegions, Regions, Source};
use crate::repo::Repo;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// What follows a word that is a path's step: `cart::total`.
const PATH_STEP: &str = "::";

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

/// One time a name stands in code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub place: Place,
    pub access: Access,
    /// In an import statement: the file brings the name in there.
    pub imported: bool,
    /// The local name that import gives it: `h` of `helper as h`.
    pub alias: Option<String>,
    /// Where the file binds a local of the name: `held` of `let held`.
    pub binds: bool,
    /// A step of a path, `git` of `git::run()`: a module or a type.
    pub leads_path: bool,
    /// The top symbol it is in: a class, an `impl Cart`, a function.
    pub owner: Option<String>,
}

/// What a review asks of a file a name stands in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Read by its grammar; otherwise its places are names only.
    pub exact: bool,
    /// Its own top-level symbols, an `impl` of another's type aside, each
    /// with the lines its name is declared on.
    pub declares: BTreeMap<String, BTreeSet<usize>>,
    /// The names of the locals it binds anywhere.
    pub binds: BTreeSet<String>,
    /// The words of its import statements: `cart` of `use crate::cart::X`.
    pub imported_words: BTreeSet<String>,
    /// The words it writes before `::`: `cart` of `cart::total()`.
    pub path_words: BTreeSet<String>,
    /// The modules it names by a string.
    pub sources: Vec<Source>,
    /// Its imports of a module's default export, under names of its own.
    pub default_imports: Vec<DefaultImport>,
}

/// Each name with every time it stands in code, and each file it stands in.
#[derive(Debug, Default)]
pub struct Found {
    pub hits: BTreeMap<String, Vec<Hit>>,
    pub files: BTreeMap<String, Facts>,
}

impl Found {
    /// Whether the file `path` names `name` anywhere in its code, its
    /// imports included.
    pub fn names(&self, path: &str, name: &str) -> bool {
        self.hits
            .get(name)
            .is_some_and(|hits| hits.iter().any(|hit| hit.place.path == path))
    }
}

/// Each of `names` with the places it stands, comments and strings left
/// out, and a generated file past `MAX_PARSE_BYTES` too, as the outlines
/// leave it.
pub fn find(
    repo: &Repo,
    outlines: &Outlines,
    regions: &CodeRegions,
    names: &BTreeSet<&str>,
) -> Result<Found> {
    let mut found = Found::default();
    if names.is_empty() {
        return Ok(found);
    }
    let code = repo
        .files()
        .map(|(path, _)| path)
        .filter(|path| outlines.defines(path));
    for path in code {
        // A file past `MAX_PARSE_BYTES` is refused unread.
        let Ok(bytes) = repo.read(path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let spelled: Vec<(usize, &str)> = words(&text)
            .filter(|(_, word)| names.contains(word))
            .collect();
        if spelled.is_empty() {
            continue;
        }
        let starts = line_starts(&text);
        let file = regions.of(repo, path, &bytes);
        let here = match &file {
            Some(regions) => in_code(&text, regions, &spelled),
            None => by_lines::spots(&text, &starts, &spelled),
        };
        // A module's name stands in an import's string: the file is kept
        // for the name that import gives its default export.
        let in_import = file
            .as_ref()
            .is_some_and(|regions| spelled.iter().any(|(at, _)| regions.is_import(*at)));
        if here.is_empty() && !in_import {
            continue;
        }
        let symbols = outlines.of(repo, path)?.symbols;
        for spot in here {
            let line = line_of(&starts, spot.at);
            let alias = spot.imported.then(|| alias(&text, &spot)).flatten();
            let (within, in_test) = within(&symbols, line);
            found
                .hits
                .entry(spot.name.to_owned())
                .or_default()
                .push(Hit {
                    place: Place {
                        path: path.to_owned(),
                        line,
                        within,
                        in_test,
                    },
                    access: spot.access,
                    imported: spot.imported,
                    alias,
                    binds: spot.binds,
                    leads_path: text[spot.at + spot.name.len()..].starts_with(PATH_STEP),
                    owner: owner(&symbols, line),
                });
        }
        found
            .files
            .insert(path.to_owned(), facts(&text, &starts, file, &symbols));
    }
    Ok(found)
}

/// The name the import at `spot` gives it, when it renames it.
fn alias(text: &str, spot: &Spot) -> Option<String> {
    renamed(&text[spot.at + spot.name.len()..]).map(str::to_owned)
}

/// A name where it stands, before its line and symbol are known.
pub(super) struct Spot<'t> {
    pub name: &'t str,
    pub at: usize,
    pub access: Access,
    pub imported: bool,
    pub binds: bool,
}

/// The names of `spelled` that stand in code, a member's key aside, each
/// time, with how it is reached, whether an import brings it in there and
/// whether a local of the name is bound there.
fn in_code<'t>(text: &str, regions: &Regions, spelled: &[(usize, &'t str)]) -> Vec<Spot<'t>> {
    let bound: HashSet<usize> = regions.bindings.iter().map(|range| range.start).collect();
    spelled
        .iter()
        .filter(|(at, _)| !regions.is_prose(*at) && !regions.is_key(*at))
        .map(|&(at, name)| Spot {
            name,
            at,
            access: access(text, at),
            imported: regions.is_import(at),
            binds: bound.contains(&at),
        })
        .collect()
}

fn facts(text: &str, starts: &[usize], regions: Option<Regions>, symbols: &[Symbol]) -> Facts {
    let mut declares: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for symbol in symbols.iter().filter(|s| s.kind != SymbolKind::Impl) {
        let line = symbol.name_line.unwrap_or(symbol.start_line);
        declares
            .entry(symbol.name.clone())
            .or_default()
            .insert(line);
    }
    let Some(regions) = regions else {
        return Facts {
            declares,
            ..Facts::default()
        };
    };
    let mut facts = Facts {
        exact: true,
        declares,
        ..Facts::default()
    };
    facts.binds = regions
        .bound(text)
        .map(|(_, name)| name.to_owned())
        .collect();
    for range in &regions.imports {
        let line = line_of(starts, range.start);
        facts
            .default_imports
            .extend(default_import(&text[range.clone()], line));
        let words = words(&text[range.clone()]).map(|(at, word)| (range.start + at, word));
        for (_, word) in words.filter(|(at, _)| !regions.is_prose(*at)) {
            facts.imported_words.insert(word.to_owned());
        }
    }
    for (step, _) in text.match_indices(PATH_STEP) {
        let before = &text[..step];
        let start = before
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word_char(*c))
            .last()
            .map(|(at, _)| at);
        if let Some(start) = start.filter(|at| !regions.is_prose(*at)) {
            facts.path_words.insert(before[start..].to_owned());
        }
    }
    facts.sources = regions.sources;
    facts
}

/// Words of letters, digits, `_` and `$`, as a TypeScript or Rust name is
/// spelled, with the byte each starts at.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = None;
    let mut chars = text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')));
    std::iter::from_fn(move || {
        for (at, c) in chars.by_ref() {
            let inside = is_word_char(c);
            match (inside, start) {
                (true, None) => start = Some(at),
                (false, Some(from)) => {
                    start = None;
                    return Some((from, &text[from..at]));
                }
                _ => {}
            }
        }
        None
    })
}

pub(super) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The byte each line starts at.
fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect()
}

/// The 1-based line the byte `at` is on.
pub(super) fn line_of(starts: &[usize], at: usize) -> usize {
    starts.partition_point(|start| *start <= at)
}

fn around(line: usize) -> impl Fn(&&Symbol) -> bool {
    move |s: &&Symbol| (s.start_line..=s.end_line).contains(&line)
}

/// The top symbol around `line`.
fn owner(symbols: &[Symbol], line: usize) -> Option<String> {
    symbols
        .iter()
        .find(around(line))
        .map(|top| top.name.clone())
}

/// The innermost symbol around `line` (`Class.member`, or the top one),
/// and whether either of them is a test.
fn within(symbols: &[Symbol], line: usize) -> (Option<String>, bool) {
    let Some(top) = symbols.iter().find(around(line)) else {
        return (None, false);
    };
    match top.children.iter().find(around(line)) {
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
        let found: Vec<(usize, &str)> = words("this.$save(_order, saveOrder2) // x").collect();
        assert_eq!(
            found,
            [
                (0, "this"),
                (5, "$save"),
                (11, "_order"),
                (19, "saveOrder2"),
                (34, "x")
            ]
        );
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
