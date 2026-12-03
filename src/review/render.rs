//! A review map as text, grouped by file as a review walks a diff: the
//! file once, each changed definition under it, then where it is used and
//! tested, each file of those once with its lines.

use super::{Place, Row};
use std::collections::BTreeMap;

/// At most this many definitions are listed: a change past it is better
/// reviewed in parts.
pub const ROWS_MAX: usize = 100;
/// Of the files that name a definition, at most this many are listed.
pub const FILES_SHOWN: usize = 5;
/// Of the lines of one such file, at most this many.
pub const LINES_SHOWN: usize = 5;
const INDENT: &str = "  ";
const NOTE: &str = "Uses are found by name: a method shares it with the methods of that name \
in other classes. Second implementations: codeglance similar --diff";

pub fn rows(rows: &[Row], reference: &str) -> String {
    if rows.is_empty() {
        return format!("no definition in code (tests left out) changed since {reference}");
    }
    let mut lines = Vec::new();
    let mut file = None;
    for row in rows.iter().take(ROWS_MAX) {
        let d = &row.definition;
        if file != Some(d.path.as_str()) {
            lines.push(d.path.clone());
            file = Some(d.path.as_str());
        }
        let name = match &d.parent {
            Some(parent) => format!("{parent}.{}", d.name),
            None => d.name.clone(),
        };
        lines.push(format!(
            "{INDENT}{}-{}  {}  {name}",
            d.line,
            d.end_line,
            d.kind.label()
        ));
        lines.push(places("used ", &row.used, "nowhere else"));
        lines.push(places("tests", &row.tests, "none names it"));
    }
    if rows.len() > ROWS_MAX {
        lines.push(format!(
            "… {} more definitions: review the change in parts",
            rows.len() - ROWS_MAX
        ));
    }
    lines.push(format!("{NOTE} {reference}"));
    lines.join("\n")
}

/// `used  3 in 2 files: a.ts:4 Cart.add, 9; b.ts:2`, or what none means.
fn places(label: &str, places: &[Place], none: &str) -> String {
    let lead = format!("{INDENT}{INDENT}{label}");
    if places.is_empty() {
        return format!("{lead}  {none}");
    }
    let mut by_file: BTreeMap<&str, Vec<&Place>> = BTreeMap::new();
    for place in places {
        by_file.entry(&place.path).or_default().push(place);
    }
    let files = by_file.len();
    let shown: Vec<String> = by_file
        .into_iter()
        .take(FILES_SHOWN)
        .map(|(path, places)| format!("{path}:{}", lines_of(&places)))
        .collect();
    let more = match files.saturating_sub(FILES_SHOWN) {
        0 => String::new(),
        left => format!("; … {left} more files"),
    };
    let count = match (places.len(), files) {
        (n, 1) => format!("{n}"),
        (n, f) => format!("{n} in {f} files"),
    };
    format!("{lead}  {count}: {}{more}", shown.join("; "))
}

/// `4 Cart.add, 9, 12 Cart.reset`: a symbol named once for the lines in a
/// row that are in it, and at most `LINES_SHOWN` lines.
fn lines_of(places: &[&Place]) -> String {
    let mut shown = Vec::new();
    let mut last = None;
    for place in places.iter().take(LINES_SHOWN) {
        shown.push(match &place.within {
            Some(within) if last != Some(within) => format!("{} {within}", place.line),
            _ => place.line.to_string(),
        });
        last = place.within.as_ref();
    }
    if places.len() > LINES_SHOWN {
        shown.push(format!("… {} more", places.len() - LINES_SHOWN));
    }
    shown.join(", ")
}
