//! Which places that spell a definition's name use it. A name in code
//! (`uses`) is a use when nothing says it is another symbol's: a file
//! that declares its own symbol of that name and does not import the
//! definition's means its own; a method or an associated function is
//! reached through its type (`Cart::new`, `Cart.of`, `Self::new` in the
//! type's `impl`) or on a value in a file that names the type, never by a
//! path through another (`Arc::new`) nor bare. What is left is a use when
//! its file is the definition's or imports it, and a name only otherwise:
//! an injected service or a dynamic call stays listed, after the uses. A
//! method in an `impl` away from its type is imported with the type
//! (`home_of`); on a value in a file that imports the module and never
//! names the type (`self.cart.total()`) it is a name only.

use super::access::Access;
use super::grown::own_type;
use super::imports::Imports;
use super::uses::{Facts, Found, Hit, Place};
use crate::find::Definition;
use crate::outline::SymbolKind;
use std::collections::BTreeSet;

/// `Self::new`: a path through the type of the `impl` it is in.
const SELF_TYPE: &str = "Self";
/// Kinds of values: one is never a step of a path, as `git` of `git::run()`.
const VALUE_KINDS: &[SymbolKind] = &[
    SymbolKind::Function,
    SymbolKind::Const,
    SymbolKind::Let,
    SymbolKind::Var,
    SymbolKind::Static,
    SymbolKind::Method,
    SymbolKind::Constructor,
    SymbolKind::Getter,
    SymbolKind::Setter,
    SymbolKind::Macro,
];

/// The places that use a definition, and those that only spell its name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uses {
    /// In its own file or in one that imports it.
    pub confirmed: Vec<Place>,
    /// The name in code, with no import of its file: another symbol of the
    /// name, or a use through injection or a dynamic call.
    pub by_name: Vec<Place>,
    /// Imports that give it another name, whose uses are not searched.
    pub renamed: Vec<Renamed>,
}

/// An import that brings a definition in under a name of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renamed {
    pub place: Place,
    pub alias: String,
}

impl Uses {
    /// Every place, the uses first.
    pub fn places(&self) -> impl Iterator<Item = &Place> {
        self.confirmed.iter().chain(&self.by_name)
    }

    /// The lists split by `test`: the places in tests, and the rest.
    pub fn partition(self, test: impl Fn(&Place) -> bool) -> (Uses, Uses) {
        let (tests_confirmed, confirmed) = self.confirmed.into_iter().partition(&test);
        let (tests_by_name, by_name) = self.by_name.into_iter().partition(&test);
        let (tests_renamed, renamed) = self
            .renamed
            .into_iter()
            .partition(|renamed| test(&renamed.place));
        (
            Uses {
                confirmed: tests_confirmed,
                by_name: tests_by_name,
                renamed: tests_renamed,
            },
            Uses {
                confirmed,
                by_name,
                renamed,
            },
        )
    }
}

/// The names to look up for `uses` to judge `definition`: its own, and its
/// type's, without which no call on a value is a use.
pub(super) fn names_judged(definition: &Definition) -> impl Iterator<Item = &str> {
    std::iter::once(definition.name.as_str()).chain(owner_of(definition))
}

/// The type a member belongs to: `Cart` of a method in `impl Sum for Cart`.
pub(super) fn owner_of(definition: &Definition) -> Option<&str> {
    definition.parent.as_deref().map(own_type)
}

/// The uses of `definition` among the places the names it is judged by
/// (`names_judged`) stand in `found`, its own lines, the import statements
/// and the bindings left out; a line once. `default_of` is the word its
/// module is imported by when it is that module's default export.
pub fn uses(
    definition: &Definition,
    found: &Found,
    imports: &Imports,
    default_of: Option<&str>,
) -> Uses {
    let mut uses = Uses::default();
    let mut seen: BTreeSet<(&str, usize)> = BTreeSet::new();
    let hits = found.hits.get(&definition.name).into_iter().flatten();
    let home = home_of(definition, found, imports);
    uses.renamed = renamed(definition, hits.clone(), found, imports);
    if let Some(module) = default_of {
        uses.renamed
            .extend(imported_as_default(definition, module, found, imports));
    }
    for hit in hits.filter(|hit| !hit.imported && !hit.binds && !own(definition, &hit.place)) {
        let Some(facts) = found.files.get(&hit.place.path) else {
            continue;
        };
        let Some(confirmed) = judge(definition, hit, facts, found, imports, home) else {
            continue;
        };
        if !seen.insert((&hit.place.path, hit.place.line)) {
            continue;
        }
        match confirmed {
            true => uses.confirmed.push(hit.place.clone()),
            false => uses.by_name.push(hit.place.clone()),
        }
    }
    uses
}

/// The imports of `definition` from its file that rename it: their uses go
/// by the new name, so none of them is counted and none is denied.
fn renamed<'h>(
    definition: &Definition,
    hits: impl Iterator<Item = &'h Hit>,
    found: &Found,
    imports: &Imports,
) -> Vec<Renamed> {
    hits.filter_map(|hit| Some((hit, hit.alias.clone()?)))
        .filter(|(hit, _)| {
            found
                .files
                .get(&hit.place.path)
                .is_some_and(|facts| imports.imports(&hit.place.path, facts, &definition.path))
        })
        .map(|(hit, alias)| Renamed {
            place: hit.place.clone(),
            alias,
        })
        .collect()
}

/// The imports of `definition`, the default export of the module named
/// `module`, each under the name it gives it there.
fn imported_as_default(
    definition: &Definition,
    module: &str,
    found: &Found,
    imports: &Imports,
) -> Vec<Renamed> {
    found
        .files
        .iter()
        .filter(|(path, facts)| imports.imports(path, facts, &definition.path))
        .flat_map(|(path, facts)| {
            facts
                .default_imports
                .iter()
                .filter(|import| import.module == module)
                .map(|import| Renamed {
                    place: Place {
                        path: path.clone(),
                        line: import.line,
                        within: None,
                        in_test: false,
                    },
                    alias: import.name.clone(),
                })
        })
        .collect()
}

/// The file that declares the type of a member written away from it, in a
/// child module's `impl`: the one file declaring the name that the
/// member's own file imports. None when its own file declares the type, or
/// when two files answer.
fn home_of<'f>(definition: &Definition, found: &'f Found, imports: &Imports) -> Option<&'f str> {
    let owner = owner_of(definition)?;
    let own = found.files.get(&definition.path)?;
    if own.declares.contains_key(owner) {
        return None;
    }
    let mut homes = found.files.iter().filter(|(path, facts)| {
        facts.declares.contains_key(owner) && imports.imports(&definition.path, own, path)
    });
    let (home, _) = homes.next()?;
    homes.next().is_none().then_some(home.as_str())
}

/// `Some(true)` for a use, `Some(false)` for a name only, `None` for
/// another symbol's place. A file no grammar read has names only.
fn judge(
    definition: &Definition,
    hit: &Hit,
    facts: &Facts,
    found: &Found,
    imports: &Imports,
    home: Option<&str>,
) -> Option<bool> {
    if !facts.exact {
        return Some(false);
    }
    if hit.leads_path && VALUE_KINDS.contains(&definition.kind) {
        return None;
    }
    let path = hit.place.path.as_str();
    let declared = facts.declares.get(&definition.name);
    if declared.is_some_and(|lines| lines.contains(&hit.place.line)) {
        return None;
    }
    let imported = std::iter::once(definition.path.as_str())
        .chain(home)
        .any(|module| path == module || imports.imports(path, facts, module));
    if let Some(owner) = owner_of(definition) {
        if member_reached(owner, definition, hit, found) {
            return Some(imported);
        }
        let on_value = matches!(hit.access, Access::Member(_));
        return (on_value && imported).then_some(false);
    }
    let shadowed = declared.is_some() || facts.binds.contains(&definition.name);
    (top_reached(hit, facts, imported) && !(shadowed && !imported)).then_some(imported)
}

/// A top-level definition is reached bare, by a path, or as a member of a
/// module: in a file that imports its own, or through a word an import
/// brings in (`words.PT` after `import * as words`); never on a value
/// elsewhere (`this.reader.PT`).
fn top_reached(hit: &Hit, facts: &Facts, imported: bool) -> bool {
    match &hit.access {
        Access::Member(word) => {
            imported || word.as_deref().is_some_and(|word| is_module(word, facts))
        }
        _ => true,
    }
}

/// A member is reached through its type `owner` (`Cart::new`, `Cart.of`,
/// `Self::new` in the type's `impl`), or on a value in a file that names
/// the type; never through another type's path (`Arc::new`) nor bare.
fn member_reached(owner: &str, definition: &Definition, hit: &Hit, found: &Found) -> bool {
    let path = hit.place.path.as_str();
    match &hit.access {
        access if access.qualifier() == Some(owner) => true,
        Access::Path(Some(word)) if word == SELF_TYPE => {
            hit.owner.as_deref().map(own_type) == Some(owner)
        }
        Access::Member(_) => path == definition.path || found.names(path, owner),
        _ => false,
    }
}

/// Whether `word` names a module in the file: an import brings it in, or
/// an import's path ends in it (`shop` of Go's `"example.com/shop"`).
fn is_module(word: &str, facts: &Facts) -> bool {
    facts.imported_words.contains(word)
        || facts
            .sources
            .iter()
            .any(|source| source.spec.rsplit('/').next() == Some(word))
}

/// Whether `place` is on the definition's own lines.
fn own(definition: &Definition, place: &Place) -> bool {
    place.path == definition.path && (definition.line..=definition.end_line).contains(&place.line)
}
