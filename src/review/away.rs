//! Members written away from their type: a Rust `impl Cart` in another
//! file than `struct Cart`. A file that uses one imports the type's file,
//! never the member's, so whoever looks only at imported files misses it.

use super::evidence::owner_of;
use crate::find::{self, Definition};
use crate::outline::{Symbol, SymbolKind};
use crate::outlines::Outlines;
use crate::repo::Repo;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

/// The files declaring each type that has a member away from it, and
/// those members.
#[derive(Debug, Default)]
pub(super) struct Away {
    members: Vec<Definition>,
    homes: BTreeMap<String, BTreeSet<String>>,
}

impl Away {
    /// Reads every outline once, side by side.
    pub fn read(repo: &Repo, outlines: &Outlines) -> Result<Away> {
        let paths: Vec<String> = repo
            .files()
            .map(|(path, _)| path)
            .filter(|path| outlines.defines(path))
            .map(str::to_owned)
            .collect();
        let read = outlines.each(repo, &paths, |path, outline| {
            let declared = declared(&outline.symbols);
            let members = find::matches("", path, &away(&outline.symbols, &declared));
            (declared, members)
        })?;
        let mut members = Vec::new();
        let mut homes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (path, (declared, away)) in paths.iter().zip(read) {
            for name in declared {
                homes.entry(name).or_default().insert(path.clone());
            }
            members.extend(away);
        }
        let owners: BTreeSet<&str> = members.iter().filter_map(owner_of).collect();
        homes.retain(|name, _| owners.contains(name.as_str()));
        Ok(Away { members, homes })
    }

    /// Each member with the files that declare a type of its owner's name.
    pub fn members(&self) -> impl Iterator<Item = (&Definition, &BTreeSet<String>)> {
        self.members
            .iter()
            .filter_map(|member| Some((member, self.homes.get(owner_of(member)?)?)))
    }

    /// The files that may declare the type of `definition`; none when it is
    /// not a member away from it.
    pub fn homes(&self, definition: &Definition) -> impl Iterator<Item = &str> {
        self.members()
            .filter(move |(member, _)| *member == definition)
            .flat_map(|(_, homes)| homes)
            .map(String::as_str)
    }
}

/// The names of the top-level symbols, an `impl` of another's type aside.
fn declared(symbols: &[Symbol]) -> BTreeSet<String> {
    symbols
        .iter()
        .filter(|symbol| symbol.kind != SymbolKind::Impl)
        .map(|symbol| symbol.name.clone())
        .collect()
}

/// The top-level `impl`s of a type the file does not declare.
fn away(symbols: &[Symbol], declared: &BTreeSet<String>) -> Vec<Symbol> {
    symbols
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::Impl)
        .filter(|symbol| !declared.contains(super::grown::own_type(&symbol.name)))
        .cloned()
        .collect()
}
