//! The short wording of a review map: the same facts as the full one, the
//! same order and the same limits.

use super::{FILES_SHOWN, LINES_SHOWN, REACHED_SHOWN};
use crate::render::line_range;
use crate::review::limits::breaches;
use crate::review::{Place, Reach, Shape, Uses};
use std::collections::BTreeMap;

pub(super) fn reached(reach: &Reach) -> Vec<String> {
    let lead = "  ";
    let mut lines = Vec::new();
    if !reach.callers.is_empty() || reach.cut > 0 {
        let mut levels: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for (level, caller) in reach.callers.iter().take(REACHED_SHOWN) {
            levels.entry(*level).or_default().push(caller);
        }
        let mut shown: Vec<String> = levels
            .iter()
            .map(|(level, callers)| format!("{level}^: {}", callers.join(", ")))
            .collect();
        if reach.callers.len() > REACHED_SHOWN {
            shown.push(format!("+{}", reach.callers.len() - REACHED_SHOWN));
        }
        if reach.cut > 0 {
            shown.push(format!("{} cut (common/many)", reach.cut));
        }
        lines.push(format!("{lead}callers {}", shown.join("; ")));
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
                    1 => "direct".to_owned(),
                    level => format!("{level}^"),
                };
                format!("{}:{}{within} ({how})", test.place.path, test.place.line)
            })
            .collect();
        if reach.tests.len() > REACHED_SHOWN {
            shown.push(format!("+{}", reach.tests.len() - REACHED_SHOWN));
        }
        lines.push(format!(
            "{lead}tests-via {}: {}",
            reach.tests.len(),
            shown.join(", ")
        ));
    }
    lines
}

/// Each grown type whole, its size and where each part of it is, so that
/// a SOLID verdict reads all of it and not the diff.
pub(super) fn grown(shapes: &[Shape]) -> Vec<String> {
    if shapes.is_empty() {
        return Vec::new();
    }
    let mut lines = vec!["grown types (read whole):".to_owned()];
    for shape in shapes {
        let traits = match shape.traits() {
            0 => String::new(),
            n => format!(" {n}t"),
        };
        let deps = match shape.deps {
            0 => String::new(),
            n => format!(" {n}d"),
        };
        let past: Vec<String> = breaches(shape)
            .iter()
            .map(|breach| format!("{} {}", breach.most, breach.what))
            .collect();
        let crowded = if past.is_empty() {
            String::new()
        } else {
            format!(" past: {}", past.join(", "))
        };
        lines.push(format!(
            " {} {} {}f{deps} {}m{traits} {}L/{}f{crowded}",
            shape.name,
            shape.kind.label(),
            shape.fields,
            shape.methods(),
            shape.lines(),
            shape.files()
        ));
        lines.push(format!("  {}", parts(shape)));
    }
    lines
}

fn parts(shape: &Shape) -> String {
    let mut by_file: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for part in &shape.parts {
        by_file
            .entry(&part.path)
            .or_default()
            .push(line_range(part.line, part.end_line));
    }
    let files = by_file.len();
    let mut shown: Vec<String> = by_file
        .into_iter()
        .take(FILES_SHOWN)
        .map(|(path, ranges)| format!("{path}:{}", ranges.join(",")))
        .collect();
    if files > FILES_SHOWN {
        shown.push(format!("+{}f", files - FILES_SHOWN));
    }
    shown.join("; ")
}

pub(super) fn uses(label: &str, uses: &Uses) -> Vec<String> {
    let none = if !uses.by_name.is_empty() {
        "0 (by import)"
    } else if !uses.renamed.is_empty() {
        "0 (by own name)"
    } else {
        "0"
    };
    let mut lines = vec![places(label, &uses.confirmed, none)];
    if !uses.by_name.is_empty() {
        let label = format!("{label}-by-name");
        lines.push(places(&label, &uses.by_name, "0"));
    }
    if !uses.renamed.is_empty() {
        let mut shown: Vec<String> = uses
            .renamed
            .iter()
            .take(FILES_SHOWN)
            .map(|r| format!("{} in {}:{}", r.alias, r.place.path, r.place.line))
            .collect();
        if uses.renamed.len() > FILES_SHOWN {
            shown.push(format!("+{}", uses.renamed.len() - FILES_SHOWN));
        }
        lines.push(format!("  {label}-as: {}", shown.join(", ")));
    }
    lines
}

fn places(label: &str, places: &[Place], none: &str) -> String {
    if places.is_empty() {
        return format!("  {label} {none}");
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
        left => format!("; +{left}f"),
    };
    let count = match (places.len(), files) {
        (n, 1) => format!("{n}"),
        (n, f) => format!("{n} in {f}f"),
    };
    format!("  {label} {count}: {}{more}", shown.join("; "))
}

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
        shown.push(format!("+{}", places.len() - LINES_SHOWN));
    }
    shown.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::SymbolKind;
    use crate::review::{MANY_METHODS, Part, Reached, Renamed};

    fn place(path: &str, line: usize, within: Option<&str>) -> Place {
        Place {
            path: path.to_owned(),
            line,
            within: within.map(str::to_owned),
            in_test: false,
        }
    }

    fn places_in(files: usize) -> Vec<Place> {
        (0..files)
            .map(|n| place(&format!("f{n}.rs"), 1, None))
            .collect()
    }

    fn renamed_in(files: usize) -> Vec<Renamed> {
        (0..files)
            .map(|n| Renamed {
                place: place(&format!("f{n}.rs"), 1, None),
                alias: "h".to_owned(),
            })
            .collect()
    }

    fn of(confirmed: Vec<Place>, by_name: Vec<Place>, renamed: Vec<Renamed>) -> Uses {
        Uses {
            confirmed,
            by_name,
            renamed,
        }
    }

    #[test]
    fn no_use_says_how_it_was_looked_for() {
        assert_eq!(uses("used", &of(vec![], vec![], vec![])), ["  used 0"]);
        assert_eq!(
            uses("used", &of(vec![], places_in(1), vec![])),
            ["  used 0 (by import)", "  used-by-name 1: f0.rs:1"]
        );
        assert_eq!(
            uses("tests", &of(vec![], vec![], renamed_in(1))),
            ["  tests 0 (by own name)", "  tests-as: h in f0.rs:1"]
        );
        // As in the full map: names found win over an alias found.
        assert_eq!(
            uses("used", &of(vec![], places_in(1), renamed_in(1)))[0],
            "  used 0 (by import)"
        );
    }

    #[test]
    fn files_lines_and_aliases_past_the_most_are_counted() {
        assert!(
            uses("used", &of(places_in(FILES_SHOWN), vec![], vec![]))[0].ends_with("; f4.rs:1")
        );
        let cut = &uses("used", &of(places_in(FILES_SHOWN + 2), vec![], vec![]))[0];
        assert!(cut.starts_with("  used 7 in 7f: f0.rs:1; "), "{cut}");
        assert!(cut.ends_with("; +2f"), "{cut}");

        let lines: Vec<Place> = (1..=LINES_SHOWN + 1)
            .map(|line| place("a.rs", line, Some(if line < 3 { "run" } else { "stop" })))
            .collect();
        assert_eq!(
            uses("used", &of(lines, vec![], vec![])),
            ["  used 6: a.rs:1 run, 2, 3 stop, 4, 5, +1"]
        );

        let aliases = uses("used", &of(vec![], vec![], renamed_in(FILES_SHOWN + 1)));
        assert!(aliases[1].ends_with("h in f4.rs:1, +1"), "{}", aliases[1]);
    }

    fn test_at(n: usize, level: usize) -> Reached {
        Reached {
            place: place(&format!("t{n}.rs"), 2, Some("it")),
            level,
        }
    }

    #[test]
    fn callers_stand_by_level_and_what_is_cut_is_counted() {
        let mut reach = Reach {
            callers: vec![(2, "up".to_owned()), (3, "top".to_owned())],
            tests: vec![test_at(0, 1), test_at(1, 2)],
            cut: 0,
        };
        assert_eq!(
            reached(&reach),
            [
                "  callers 2^: up; 3^: top",
                "  tests-via 2: t0.rs:2 it (direct), t1.rs:2 it (2^)"
            ]
        );

        // Only direct tests: the line of tests has them already.
        reach.tests.truncate(1);
        reach.callers.clear();
        reach.cut = 3;
        assert_eq!(reached(&reach), ["  callers 3 cut (common/many)"]);
        reach.cut = 0;
        assert!(reached(&reach).is_empty());

        reach.callers = (0..REACHED_SHOWN + 2)
            .map(|n| (2, format!("up{n}")))
            .collect();
        reach.tests = (0..REACHED_SHOWN + 3).map(|n| test_at(n, 2)).collect();
        let lines = reached(&reach);
        assert!(lines[0].ends_with("up7; +2"), "{}", lines[0]);
        assert!(
            lines[1].starts_with("  tests-via 11: t0.rs:2"),
            "{}",
            lines[1]
        );
        assert!(lines[1].ends_with("t7.rs:2 it (2^), +3"), "{}", lines[1]);
    }

    fn part(path: String, of_trait: Option<&str>, methods: usize) -> Part {
        Part {
            path,
            line: 1,
            end_line: 9,
            of_trait: of_trait.map(str::to_owned),
            methods,
        }
    }

    #[test]
    fn a_grown_type_shows_its_size_its_parts_and_the_limits_it_is_past() {
        assert!(grown(&[]).is_empty());
        let mut shape = Shape {
            name: "Cart".to_owned(),
            kind: SymbolKind::Struct,
            fields: 2,
            deps: 0,
            parts: vec![part("a.rs".to_owned(), None, 1)],
        };
        assert_eq!(
            grown(std::slice::from_ref(&shape)),
            [
                "grown types (read whole):",
                " Cart struct 2f 1m 9L/1f",
                "  a.rs:1-9"
            ]
        );

        shape.deps = 1;
        shape.parts = (0..FILES_SHOWN + 1)
            .map(|n| part(format!("p{n}.rs"), (n == 0).then_some("Show"), MANY_METHODS))
            .collect();
        let lines = grown(&[shape]);
        assert!(lines[1].starts_with(" Cart struct 2f 1d "), "{}", lines[1]);
        assert!(lines[1].contains("m 1t "), "{}", lines[1]);
        assert!(
            lines[1].contains(&format!(" past: {MANY_METHODS} methods")),
            "{}",
            lines[1]
        );
        assert!(lines[2].ends_with("p4.rs:1-9; +1f"), "{}", lines[2]);
    }
}
