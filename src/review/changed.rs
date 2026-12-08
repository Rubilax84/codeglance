//! Which definitions a change touched: in each changed file but a test
//! (one that is not code has none), the symbols whose lines the diff
//! gained, a test inside the file (Rust's `#[test]`) left out too. Of a class, the members it touched; the class itself when it
//! touched none of them but its own lines, or only its constructor, whose
//! uses are the class's.

use crate::diff::{Hunks, Lines};
use crate::find::Definition;
use crate::outline::{Symbol, SymbolKind};
use crate::outlines::Outlines;
use crate::repo::Repo;
use crate::search::is_test;
use anyhow::Result;

pub fn definitions(repo: &Repo, outlines: &Outlines, hunks: &Hunks) -> Result<Vec<Definition>> {
    let mut found = Vec::new();
    for (path, lines) in hunks {
        // A moved submodule or a changed symlink is in the diff, and is no
        // file to outline.
        if is_test(path) || repo.blob(path).is_none() {
            continue;
        }
        for symbol in &outlines.of(repo, path)?.symbols {
            touched(path, symbol, lines, &mut found);
        }
    }
    Ok(found)
}

fn touched(path: &str, symbol: &Symbol, lines: &[Lines], found: &mut Vec<Definition>) {
    let hit = |s: &Symbol| lines.iter().any(|l| l.overlaps(s.start_line, s.end_line));
    if symbol.is_test() || !hit(symbol) {
        return;
    }
    let members: Vec<&Symbol> = symbol
        .children
        .iter()
        .filter(|member| member.kind != SymbolKind::Constructor && hit(member))
        .collect();
    if members.is_empty() {
        found.push(Definition::of(path, symbol, None));
    }
    for member in members.into_iter().filter(|member| !member.is_test()) {
        found.push(Definition::of(path, member, Some(&symbol.name)));
    }
}
