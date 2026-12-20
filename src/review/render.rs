//! A review map as text, grouped by file as a review walks a diff: the
//! file once, each changed definition under it, then where it is used and
//! tested, each file of those once with its lines.

use super::limits::breaches;
use super::{Place, Reach, Renamed, Row, Shape, Uses};
use std::collections::BTreeMap;

mod compact;

/// At most this many definitions are listed: a change past it is better
/// reviewed in parts.
pub const ROWS_MAX: usize = 100;
/// Of the files that name a definition, at most this many are listed.
pub const FILES_SHOWN: usize = 5;
/// Of the lines of one such file, at most this many.
pub const LINES_SHOWN: usize = 5;
const INDENT: &str = "  ";
const GROWN: &str = "Types it grows, whole: read every part before a SOLID verdict";
const NOTE: &str = "Uses are names in code, not in comments or strings: \"used\" in its own file \
or one importing it, \"by name\" with no import of it, maybe another symbol or an injected use. \
Second implementations: codeglance similar --diff";
/// Said once under a map that follows callers.
pub(super) const CHAIN_NOTE: &str = "Callers and the tests reached through them are followed by name, \
not by types or imports: approximate, a name too common is not followed";
/// Of the callers above the direct ones, and of the tests reached, at most
/// this many are listed.
const REACHED_SHOWN: usize = 8;
/// What a list says when only names were found.
const NONE_CONFIRMED: &str = "none through an import";
const BY_NAME: &str = "by name";
/// What a list says when an import renames the definition: its uses go by
/// the new name, so none is not nowhere.
const NONE_BY_ITS_NAME: &str = "none by its own name";
const RENAMED: &str = "imported as";

pub(super) const CHAIN_NOTE_COMPACT: &str =
    "callers/tests-via: by name, approximate; common names skipped";
const NOTE_COMPACT: &str = "uses: code identifiers only; used=same file/import, \
by-name=unimported (may collide/DI); similar: codeglance similar --diff";

pub fn review(rows: &[Row], reaches: &[Reach], shapes: &[Shape], reference: &str) -> String {
    review_styled(rows, reaches, shapes, reference, false)
}

/// Compact review map preserving ordered literal path headers, line ranges,
/// kinds, exact names, concise labels, certainty warnings, totals and omissions.
pub fn review_compact(
    rows: &[Row],
    reaches: &[Reach],
    shapes: &[Shape],
    reference: &str,
) -> String {
    review_styled(rows, reaches, shapes, reference, true)
}

fn review_styled(
    rows: &[Row],
    reaches: &[Reach],
    shapes: &[Shape],
    reference: &str,
    compact: bool,
) -> String {
    if rows.is_empty() {
        return if compact {
            format!("no changed definitions (tests excluded) since {reference}")
        } else {
            format!("no definition in code (tests left out) changed since {reference}")
        };
    }
    let (mut lines, chained) = definitions_styled(rows, reaches, compact);
    if rows.len() > ROWS_MAX {
        let left = rows.len() - ROWS_MAX;
        lines.push(if compact {
            format!("+{left} more definitions (review in parts)")
        } else {
            format!("… {left} more definitions: review the change in parts")
        });
    }
    lines.extend(if compact {
        compact::grown(shapes)
    } else {
        grown(shapes)
    });
    if chained {
        lines.push(if compact {
            format!("{CHAIN_NOTE_COMPACT}.")
        } else {
            format!("{CHAIN_NOTE}.")
        });
    }
    lines.push(if compact {
        format!("{NOTE_COMPACT} {reference}")
    } else {
        format!("{NOTE} {reference}")
    });
    lines.join("\n")
}

/// Each of the first `ROWS_MAX` of `rows` under its file, the file once for
/// the rows in a row: the definition, where it is used and tested, and
/// what its callers reach; and whether any of them followed callers.
pub(super) fn definitions(rows: &[Row], reaches: &[Reach]) -> (Vec<String>, bool) {
    definitions_styled(rows, reaches, false)
}

pub(super) fn definitions_compact(rows: &[Row], reaches: &[Reach]) -> (Vec<String>, bool) {
    definitions_styled(rows, reaches, true)
}

fn definitions_styled(rows: &[Row], reaches: &[Reach], compact: bool) -> (Vec<String>, bool) {
    let mut lines = Vec::new();
    let mut file = None;
    let mut chained = false;
    let indent = if compact { " " } else { INDENT };
    for (at, row) in rows.iter().take(ROWS_MAX).enumerate() {
        let d = &row.definition;
        if file != Some(d.path.as_str()) {
            lines.push(d.path.clone());
            file = Some(d.path.as_str());
        }
        let name = match &d.parent {
            Some(parent) => format!("{parent}.{}", d.name),
            None => d.name.clone(),
        };
        if compact {
            let range = crate::render::line_range(d.line, d.end_line);
            lines.push(format!("{indent}{range} {} {name}", d.kind.label()));
            lines.extend(compact::uses("used", &row.used));
            lines.extend(compact::uses("tests", &row.tests));
        } else {
            lines.push(format!(
                "{indent}{}-{}  {}  {name}",
                d.line,
                d.end_line,
                d.kind.label()
            ));
            lines.extend(uses("used ", &row.used, "nowhere else"));
            lines.extend(uses("tests", &row.tests, "none names it"));
        }
        if let Some(reach) = reaches.get(at).filter(|reach| reach.beyond_direct()) {
            lines.extend(if compact {
                compact::reached(reach)
            } else {
                reached(reach)
            });
            chained = true;
        }
    }
    (lines, chained)
}

/// `callers  2 up: Seat.look, run; 3 up: main` and `tests reached  3,
/// closest first: a.rs:12 claims_hold (names it), b.rs:40 board (2 up)`.
fn reached(reach: &Reach) -> Vec<String> {
    let lead = format!("{INDENT}{INDENT}");
    let mut lines = Vec::new();
    if !reach.callers.is_empty() || reach.cut > 0 {
        let mut levels: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for (level, caller) in reach.callers.iter().take(REACHED_SHOWN) {
            levels.entry(*level).or_default().push(caller);
        }
        let mut shown: Vec<String> = levels
            .iter()
            .map(|(level, callers)| format!("{level} up: {}", callers.join(", ")))
            .collect();
        if reach.callers.len() > REACHED_SHOWN {
            shown.push(format!("… {} more", reach.callers.len() - REACHED_SHOWN));
        }
        if reach.cut > 0 {
            shown.push(format!(
                "{} not followed (too common or too many)",
                reach.cut
            ));
        }
        lines.push(format!("{lead}callers  {}", shown.join("; ")));
    }
    if reach.tests.iter().any(|test| test.level > 1) {
        let mut shown: Vec<String> = reach
            .tests
            .iter()
            .take(REACHED_SHOWN)
            .map(|test| {
                let within = test
                    .place
                    .within
                    .as_deref()
                    .map_or(String::new(), |w| format!(" {w}"));
                let how = match test.level {
                    1 => "names it".to_owned(),
                    level => format!("{level} up"),
                };
                format!("{}:{}{within} ({how})", test.place.path, test.place.line)
            })
            .collect();
        if reach.tests.len() > REACHED_SHOWN {
            shown.push(format!("… {} more", reach.tests.len() - REACHED_SHOWN));
        }
        lines.push(format!(
            "{lead}tests reached  {}, closest first: {}",
            reach.tests.len(),
            shown.join(", ")
        ));
    }
    lines
}

/// Each grown type whole, its size and where each part of it is, so that
/// a SOLID verdict reads all of it and not the diff.
fn grown(shapes: &[Shape]) -> Vec<String> {
    if shapes.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![GROWN.to_owned()];
    for shape in shapes {
        let traits = match shape.traits() {
            0 => String::new(),
            n => format!(", {n} trait impls"),
        };
        let deps = match shape.deps {
            0 => String::new(),
            n => format!(", {n} deps"),
        };
        lines.push(format!(
            "{INDENT}{}  {}  {} fields{deps}, {} methods{traits}, {} lines in {}{}",
            shape.name,
            shape.kind.label(),
            shape.fields,
            shape.methods(),
            shape.lines(),
            files(shape.files()),
            crowded(shape)
        ));
        lines.push(format!("{INDENT}{INDENT}{}", parts(shape)));
    }
    lines
}

fn files(n: usize) -> String {
    match n {
        1 => "1 file".to_owned(),
        n => format!("{n} files"),
    }
}

/// `  past 15 methods and 6 deps: one job still?`, or nothing.
fn crowded(shape: &Shape) -> String {
    let past: Vec<String> = breaches(shape)
        .iter()
        .map(|breach| format!("{} {}", breach.most, breach.what))
        .collect();
    match past.is_empty() {
        true => String::new(),
        false => format!("  past {}: one job still?", past.join(" and ")),
    }
}

/// `a.rs:3-9, 11-40; b.rs:1-20`: each file once, at most `FILES_SHOWN`.
fn parts(shape: &Shape) -> String {
    let mut by_file: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for part in &shape.parts {
        by_file
            .entry(&part.path)
            .or_default()
            .push(format!("{}-{}", part.line, part.end_line));
    }
    let files = by_file.len();
    let mut shown: Vec<String> = by_file
        .into_iter()
        .take(FILES_SHOWN)
        .map(|(path, ranges)| format!("{path}:{}", ranges.join(", ")))
        .collect();
    if files > FILES_SHOWN {
        shown.push(format!("… {} more files", files - FILES_SHOWN));
    }
    shown.join("; ")
}

/// The uses, then the places that only spell the name under a label of
/// their own, then the imports that rename it; `none` when there is none
/// of them.
fn uses(label: &str, uses: &Uses, none: &str) -> Vec<String> {
    let none = match uses.renamed.is_empty() {
        true => none,
        false => NONE_BY_ITS_NAME,
    };
    let mut lines = vec![match uses.by_name.is_empty() {
        true => places(label, &uses.confirmed, none),
        false => places(label, &uses.confirmed, NONE_CONFIRMED),
    }];
    if !uses.by_name.is_empty() {
        let label = format!("{} {BY_NAME}", label.trim_end());
        lines.push(places(&label, &uses.by_name, none));
    }
    if !uses.renamed.is_empty() {
        lines.push(renamed(label, &uses.renamed));
    }
    lines
}

/// `used imported as  h in a.py:1, sum in b.ts:3`, at most `FILES_SHOWN`.
fn renamed(label: &str, renamed: &[Renamed]) -> String {
    let mut shown: Vec<String> = renamed
        .iter()
        .take(FILES_SHOWN)
        .map(|r| format!("{} in {}:{}", r.alias, r.place.path, r.place.line))
        .collect();
    if renamed.len() > FILES_SHOWN {
        shown.push(format!("… {} more", renamed.len() - FILES_SHOWN));
    }
    format!(
        "{INDENT}{INDENT}{} {RENAMED}  {}",
        label.trim_end(),
        shown.join(", ")
    )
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
