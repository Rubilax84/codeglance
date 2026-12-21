//! A project map that fits a budget of tokens: every file of the scope
//! ranked by how many other files name what it exports (`named`), its
//! definitions by the same count, and the most named emitted first until
//! the budget is spent, with what was left out counted at the end. A name
//! is matched as a word, so another symbol of the same name counts too:
//! the order is approximate, and the map says so. A name in a tenth of
//! the code or more is taken for another symbol's and counts for nothing.

pub(crate) mod architecture;
use crate::named::Naming;
use crate::outline::{Outline, Symbol};
use crate::render::{map_header, map_line};
use crate::scope::Scope;
use std::collections::BTreeSet;

/// What a token is taken to weigh, in bytes of an answer: about four for
/// code and paths.
pub const BYTES_PER_TOKEN: usize = 4;
/// A name in more than one in this many files of code (`read`, `of`) is
/// too common to rank by: it counts for nothing.
pub const COMMON_SHARE: usize = 10;
/// Nor is a name common in fewer files than this, however small the code.
pub const COMMON_FLOOR: usize = 20;

/// A file of the map with its rank: how many other files name one of the
/// definitions it exports, and those definitions, the most named first.
#[derive(Debug)]
pub struct Ranked<'r> {
    pub path: &'r str,
    pub outline: &'r Outline,
    pub named_in: usize,
    pub symbols: Vec<&'r Symbol>,
}

/// The names `rows` export, to look up once for all of them.
pub fn exported_names(rows: &[(String, Outline)]) -> BTreeSet<&str> {
    rows.iter()
        .flat_map(|(_, outline)| exported(outline))
        .map(|symbol| symbol.name.as_str())
        .collect()
}

/// `rows` the most named first, a tie by path.
pub fn rank<'r>(rows: &'r [(String, Outline)], naming: &Naming) -> Vec<Ranked<'r>> {
    let common = (naming.code_files() / COMMON_SHARE).max(COMMON_FLOOR);
    let mut ranked: Vec<Ranked> = rows
        .iter()
        .map(|(path, outline)| {
            let mut symbols: Vec<(&Symbol, usize)> = exported(outline)
                .map(|symbol| (symbol, naming.other_files(&symbol.name, path).count()))
                .map(|(symbol, count)| (symbol, if count > common { 0 } else { count }))
                .collect();
            symbols.sort_by_key(|(symbol, count)| (std::cmp::Reverse(*count), symbol.start_line));
            let naming_files: BTreeSet<&str> = symbols
                .iter()
                .filter(|(_, count)| *count > 0)
                .flat_map(|(symbol, _)| naming.other_files(&symbol.name, path))
                .collect();
            Ranked {
                path,
                outline,
                named_in: naming_files.len(),
                symbols: symbols.into_iter().map(|(symbol, _)| symbol).collect(),
            }
        })
        .collect();
    ranked.sort_by(|a, b| b.named_in.cmp(&a.named_in).then(a.path.cmp(b.path)));
    ranked
}

/// The map of `ranked` in at most `budget` tokens, its header and its last
/// line included unless the budget cannot hold even those.
pub fn fitted(scope: &Scope, ranked: &[Ranked], budget: usize) -> String {
    let room = budget.saturating_mul(BYTES_PER_TOKEN);
    let header = map_header(scope, ranked.len());
    let mut left_files = ranked.len();
    let mut left_symbols: usize = ranked.iter().map(|file| file.symbols.len()).sum();
    // The counts only fall, so the footer never grows past this.
    let mut used = header.len() + footer(left_files, left_symbols, budget).len() + 1;
    let mut lines = vec![header];
    for file in ranked {
        let Some(line) = (0..=file.symbols.len()).rev().find_map(|shown| {
            let line = map_line(
                scope,
                file.path,
                file.outline,
                &named(file),
                file.symbols[..shown].iter().copied(),
            );
            (used + line.len() < room).then_some((line, shown))
        }) else {
            break;
        };
        used += line.0.len() + 1;
        lines.push(line.0);
        left_files -= 1;
        left_symbols -= line.1;
    }
    lines.push(footer(left_files, left_symbols, budget));
    lines.join("\n")
}

/// `named in 12` beside a file other files name.
fn named(file: &Ranked) -> String {
    match file.named_in {
        0 => String::new(),
        count => format!("named in {count}"),
    }
}

fn footer(files: usize, symbols: usize, budget: usize) -> String {
    let order = "Most named first (by name, approximate)";
    match (files, symbols) {
        (0, 0) => format!("{order}."),
        (0, symbols) => format!("{order}; left out for {budget} tokens: {symbols} definitions."),
        (files, symbols) => {
            format!("{order}; left out for {budget} tokens: {files} files, {symbols} definitions.")
        }
    }
}

fn exported(outline: &Outline) -> impl Iterator<Item = &Symbol> {
    outline.symbols.iter().filter(|symbol| symbol.exported)
}
