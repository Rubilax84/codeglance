//! Code nothing seems to use: each top-level definition of the code in
//! scope that no other file of the repository names, and that its own file
//! names only where it declares it. Found by name (`named`), so a name in
//! a comment, a string or another symbol of the same name keeps a
//! definition off the list, and a use the name cannot show (a renamed
//! import, a public API reached through `pub mod`, a name built at run
//! time) is missed: a list to check, never to delete from unread.
//!
//! Left out as wired from outside the code: tests, entry files and their
//! definitions (`main`, `lib.rs`, `index.ts`, `__init__.py`), the members
//! of a class or an `impl` (a trait's methods are called through it), and
//! a definition a framework or the compiler takes by an attribute or a
//! decorator (`@Component`, `#[tokio::main]`, `#[no_mangle]`).

mod wired;

use crate::named::Naming;
use crate::outline::{Outline, Symbol, SymbolKind};
use crate::outlines::Outlines;
use crate::repo::Repo;
use crate::scope;
use crate::search::is_test;
use anyhow::Result;
use std::collections::BTreeSet;
use wired::{is_entry_file, is_wired};

/// The most definitions listed; the rest are counted.
pub const DEAD_SHOWN: usize = 200;
/// What the list says it is.
const NOTE: &str = "No other file names these, and their own file only declares them. \
Found by name, so approximate: a renamed import, a public API exported whole or a name \
built at run time is missed; read each before deleting it.";

/// A definition nothing seems to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unused {
    pub path: String,
    pub kind: SymbolKind,
    pub name: String,
    pub start_line: usize,
    pub end_line: usize,
}

/// The definitions of the code in `target` (the whole repository without
/// one) that nothing seems to use, by path and line.
pub fn unused(repo: &Repo, outlines: &Outlines, target: Option<&str>) -> Result<Vec<Unused>> {
    let mut files = Vec::new();
    for path in scope::paths(repo, target)? {
        if outlines.defines(&path) && !is_test(&path) && !is_entry_file(&path) {
            let outline = outlines.of(repo, &path)?;
            files.push((path, outline));
        }
    }
    let names: BTreeSet<&str> = files
        .iter()
        .flat_map(|(_, outline)| candidates(outline))
        .map(|symbol| symbol.name.as_str())
        .collect();
    let naming = Naming::find(repo, outlines, &names)?;
    let mut unused: Vec<Unused> = Vec::new();
    for (path, outline) in &files {
        for symbol in candidates(outline).filter(|s| unnamed(s, path, outline, &naming)) {
            match unused.last_mut() {
                // An overload, or a declaration beside its body: one entry.
                Some(last) if last.path == *path && last.name == symbol.name => {
                    last.end_line = last.end_line.max(symbol.end_line);
                }
                _ => unused.push(Unused {
                    path: path.clone(),
                    kind: symbol.kind,
                    name: symbol.name.clone(),
                    start_line: symbol.start_line,
                    end_line: symbol.end_line,
                }),
            }
        }
    }
    Ok(unused)
}

/// The list as text: each file with its definitions, then the count and
/// what it is.
pub fn render(unused: &[Unused]) -> String {
    if unused.is_empty() {
        return format!("Nothing found unused. {NOTE}");
    }
    let mut lines = Vec::new();
    let mut last = None;
    for found in unused.iter().take(DEAD_SHOWN) {
        if last != Some(found.path.as_str()) {
            lines.push(found.path.clone());
            last = Some(found.path.as_str());
        }
        lines.push(format!(
            "  {}-{}  {}  {}",
            found.start_line,
            found.end_line,
            found.kind.label(),
            found.name
        ));
    }
    if unused.len() > DEAD_SHOWN {
        lines.push(format!("… {} more", unused.len() - DEAD_SHOWN));
    }
    let files: BTreeSet<&str> = unused.iter().map(|u| u.path.as_str()).collect();
    lines.push(format!(
        "{} definitions in {} files. {NOTE}",
        unused.len(),
        files.len()
    ));
    lines.join("\n")
}

/// The top-level definitions of `outline` that may be unused.
fn candidates(outline: &Outline) -> impl Iterator<Item = &Symbol> {
    outline
        .symbols
        .iter()
        .filter(|symbol| !matches!(symbol.kind, SymbolKind::Impl | SymbolKind::Module))
        // A Rust test is attributed, `#[test]` or `#[cfg(test)]`: wired too.
        .filter(|symbol| !is_wired(symbol))
}

/// Whether no file but `path` names `symbol`, and `path` names it no more
/// often than it declares it (an overload, a `declare` beside a body).
fn unnamed(symbol: &Symbol, path: &str, outline: &Outline, naming: &Naming) -> bool {
    let declared = outline
        .symbols
        .iter()
        .filter(|other| other.name == symbol.name)
        .count();
    naming.other_files(&symbol.name, path).next().is_none()
        && naming.in_file(&symbol.name, path) <= declared
}
