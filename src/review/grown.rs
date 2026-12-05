//! The types a change grows, each measured whole: a struct with every
//! `impl` of it, in whichever files they are, or a class with its members.
//! A change that reads clean as a diff can still add the twentieth method
//! to a type that already does several jobs; only the whole type shows it.

use super::uses::Place;
use crate::find::Definition;
use crate::outline::{Symbol, SymbolKind};
use crate::outlines::Outlines;
use crate::repo::Repo;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Past this many methods of its own a type is asked whether it still
/// does one job.
pub const MANY_METHODS: usize = 15;
/// Past this many fields, the same.
pub const MANY_FIELDS: usize = 10;
/// The kinds a type is defined as; an `impl` only adds to one.
const TYPE_KINDS: &[SymbolKind] = &[SymbolKind::Struct, SymbolKind::Class, SymbolKind::Enum];
const METHOD_KINDS: &[SymbolKind] = &[
    SymbolKind::Method,
    SymbolKind::Constructor,
    SymbolKind::Getter,
    SymbolKind::Setter,
];
const TRAIT_SEPARATOR: &str = " for ";

/// One stretch of a type's code: its definition or one `impl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub path: String,
    pub line: usize,
    pub end_line: usize,
    /// The trait an `impl` is of; `None` for the type's own code.
    pub of_trait: Option<String>,
    pub methods: usize,
}

/// A type whole: its definition first, then each `impl` by path and line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub name: String,
    pub kind: SymbolKind,
    pub fields: usize,
    pub parts: Vec<Part>,
}

impl Shape {
    /// Its own methods: of the definition and of every `impl` not of a trait.
    pub fn methods(&self) -> usize {
        self.own().map(|part| part.methods).sum()
    }

    /// How many traits it implements here.
    pub fn traits(&self) -> usize {
        self.parts.len() - self.own().count()
    }

    pub fn files(&self) -> usize {
        let paths: BTreeSet<&str> = self.parts.iter().map(|p| p.path.as_str()).collect();
        paths.len()
    }

    pub fn lines(&self) -> usize {
        self.parts.iter().map(|p| p.end_line + 1 - p.line).sum()
    }

    fn own(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|part| part.of_trait.is_none())
    }
}

/// Each type `changed` grew, by name with the file it grew in: the class
/// or the `impl` a changed member is in, or a changed type itself.
pub fn grown(changed: &[Definition]) -> BTreeSet<(String, String)> {
    let grew = |d: &Definition| match &d.parent {
        Some(parent) => Some(parent.clone()),
        None if d.kind == SymbolKind::Impl || TYPE_KINDS.contains(&d.kind) => Some(d.name.clone()),
        None => None,
    };
    changed
        .iter()
        .filter_map(|d| grew(d).map(|name| (own_type(&name).to_owned(), d.path.clone())))
        .collect()
}

/// The shape of each grown type, read from the files that name it
/// (`found`): a name no struct, class or enum answers (a trait, a module)
/// has none. Of two types of one name, the one nearest the file wins,
/// for the change and for each `impl` alike.
pub fn shapes(
    repo: &Repo,
    outlines: &Outlines,
    grown: &BTreeSet<(String, String)>,
    found: &BTreeMap<String, Vec<Place>>,
) -> Result<Vec<Shape>> {
    let mut by_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (name, path) in grown {
        by_name.entry(name).or_default().push(path);
    }
    let mut shapes: Vec<Shape> = Vec::new();
    for (name, grown_in) in by_name {
        let pieces = Pieces::read(repo, outlines, name, found.get(name))?;
        for path in grown_in {
            let Some(home) = nearest(&pieces.homes, path) else {
                continue;
            };
            let shape = pieces.shape(name, home);
            if !shapes.contains(&shape) {
                shapes.push(shape);
            }
        }
    }
    Ok(shapes)
}

/// A type's definition: where it is, and what the outline counted of it.
struct Home {
    part: Part,
    kind: SymbolKind,
    fields: usize,
}

/// Where a name is defined as a type, and its `impl` blocks.
struct Pieces {
    homes: Vec<Home>,
    impls: Vec<Part>,
}

impl Pieces {
    fn read(
        repo: &Repo,
        outlines: &Outlines,
        name: &str,
        places: Option<&Vec<Place>>,
    ) -> Result<Pieces> {
        let paths: BTreeSet<&str> = places
            .into_iter()
            .flatten()
            .map(|place| place.path.as_str())
            .collect();
        let mut pieces = Pieces {
            homes: Vec::new(),
            impls: Vec::new(),
        };
        for path in paths {
            for symbol in outlines.of(repo, path)?.symbols {
                let part = |of_trait| Part {
                    path: path.to_owned(),
                    line: symbol.start_line,
                    end_line: symbol.end_line,
                    of_trait,
                    methods: methods(&symbol),
                };
                if symbol.kind == SymbolKind::Impl && own_type(&symbol.name) == name {
                    pieces.impls.push(part(trait_of(&symbol.name)));
                } else if TYPE_KINDS.contains(&symbol.kind) && symbol.name == name {
                    pieces.homes.push(Home {
                        part: part(None),
                        kind: symbol.kind,
                        fields: symbol.fields,
                    });
                }
            }
        }
        Ok(pieces)
    }

    /// `home` with every `impl` nearer to it than to another of its name.
    fn shape(&self, name: &str, home: &Home) -> Shape {
        let mine =
            |part: &&Part| nearest(&self.homes, &part.path).is_some_and(|h| h.part == home.part);
        let mut parts = vec![home.part.clone()];
        parts.extend(self.impls.iter().filter(mine).cloned());
        Shape {
            name: name.to_owned(),
            kind: home.kind,
            fields: home.fields,
            parts,
        }
    }
}

fn methods(symbol: &Symbol) -> usize {
    symbol
        .children
        .iter()
        .filter(|child| METHOD_KINDS.contains(&child.kind))
        .count()
}

/// `Cart` of `Display for Cart`: the type an `impl` adds to.
fn own_type(name: &str) -> &str {
    name.rsplit(TRAIT_SEPARATOR).next().unwrap_or(name)
}

fn trait_of(name: &str) -> Option<String> {
    name.rsplit_once(TRAIT_SEPARATOR)
        .map(|(of, _)| of.to_owned())
}

/// The home whose file shares the most folders with `path`; the first of
/// a tie.
fn nearest<'h>(homes: &'h [Home], path: &str) -> Option<&'h Home> {
    let shared = |home: &Home| {
        Path::new(&home.part.path)
            .components()
            .zip(Path::new(path).components())
            .take_while(|(a, b)| a == b)
            .count()
    };
    homes.iter().rev().max_by_key(|home| shared(home))
}
