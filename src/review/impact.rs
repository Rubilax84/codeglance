//! A bounded reverse dependency graph for one diff. Unlike the broad
//! name-based review, every hop here goes through the direct-use judge.
//! One pass per level serves all changed definitions and all shared callers.

use super::heritage::Heritage;
use super::{
    CHAIN_DEPTH_MAX, CHAIN_HITS_MAX, CHAIN_NAMES_MAX, Place, ROWS_MAX, Review, Verdict, limits,
    rows_of,
};
use super::{Row, access::Access, uses::Found};
use crate::find::Definition;
use crate::outline::Outline;
use crate::outlines::Outlines;
use crate::regions::CodeRegions;
use crate::repo::Repo;
use crate::shown::echoed;
use crate::shown::shown;
use anyhow::Result;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

// Import evidence alone can be misleading when a caller binds a local
// with the same spelling. Keep qualified uses and other callers intact.
pub(super) fn demote_ambiguous(rows: &mut [Row], found: &Found) {
    for row in rows {
        let Some(hits) = found.hits.get(&row.definition.name) else {
            continue;
        };
        let mut bindings = BTreeMap::new();
        for hit in hits.iter().filter(|h| h.binds) {
            if let Some(scope) = &hit.place.within {
                bindings
                    .entry((&hit.place.path, scope))
                    .or_insert(hit.place.line);
            }
        }
        // Rust free functions are reached bare or via ::, never via a
        // receiver. An import of the crate root does not make x.main()
        // a use of the program entry point.
        let free = row.definition.parent.is_none()
            && row.definition.kind == crate::outline::SymbolKind::Function
            && row.definition.path.ends_with(".rs");
        if bindings.is_empty() && !free {
            continue;
        }
        let mut plausible = BTreeSet::new();
        for hit in hits.iter().filter(|hit| !hit.imported && !hit.binds) {
            let place = &hit.place;
            if free && matches!(hit.access, Access::Member(_)) {
                continue;
            }
            if hit.access == Access::Bare
                && let Some(scope) = &place.within
                && bindings
                    .get(&(&place.path, scope))
                    .is_some_and(|&line| line <= place.line)
            {
                continue;
            }
            plausible.insert((&place.path, place.line));
        }
        for uses in [&mut row.tests, &mut row.used] {
            let (weak, strong): (Vec<_>, Vec<_>) = uses
                .confirmed
                .drain(..)
                .partition(|p| !plausible.contains(&(&p.path, p.line)));
            uses.by_name.extend(weak);
            uses.confirmed = strong;
        }
    }
}

type Key = (String, usize, Option<String>, String);

fn key(d: &Definition) -> Key {
    (d.path.clone(), d.line, d.parent.clone(), d.name.clone())
}

fn label(d: &Definition) -> String {
    let name = match &d.parent {
        Some(parent) => format!("{parent}.{}", d.name),
        None => d.name.clone(),
    };
    format!("{}:{} {}", shown(&d.path), d.line, shown(&name))
}

// Match the enclosing symbol using both the reported name and the line.
// Two declarations on the same line must not silently select the first.
pub(super) fn caller(outline: &Outline, place: &Place) -> Option<Definition> {
    let wanted = place.within.as_deref()?;
    let contains = |s: &&crate::outline::Symbol| (s.start_line..=s.end_line).contains(&place.line);
    let mut enclosing = outline.symbols.iter().filter(contains);
    let top = enclosing.next()?;
    if enclosing.next().is_some() {
        return None;
    }
    let mut members = top.children.iter().filter(contains);
    match members.next() {
        Some(member)
            if members.next().is_none() && format!("{}.{}", top.name, member.name) == wanted =>
        {
            Some(Definition::of(&place.path, member, Some(&top.name)))
        }
        None if top.name == wanted => Some(Definition::of(&place.path, top, None)),
        _ => None,
    }
}

// Each destination keeps one shortest route per changed definition.
#[derive(Default)]
struct Routes(BTreeMap<usize, Vec<String>>);

impl Routes {
    fn extend(&mut self, paths: &Routes, step: &str) {
        for (&root, path) in &paths.0 {
            self.0.entry(root).or_insert_with(|| {
                let mut route = path.clone();
                route.push(step.to_owned());
                route
            });
        }
    }

    fn closest(&self) -> usize {
        self.0.values().map(Vec::len).min().unwrap_or(1) - 1
    }
}

#[derive(Default)]
pub(super) struct Impact {
    links: Vec<String>,
    checks: Vec<String>,
    omitted: usize,
    roots: Vec<String>,
    tests: BTreeMap<String, Routes>,
    sources: BTreeSet<String>,
    weak: usize,
    aliases: usize,
    skipped: usize,
}

impl Review {
    /// Advisory test order. Preserve the normal review's strict size checks.
    pub fn impact(&self, reference: &str, depth: usize, compact: bool) -> Result<Verdict> {
        let measured = self.measure_with(reference, demote_ambiguous)?;
        let repo = &measured.repo;
        let depth = depth.clamp(1, CHAIN_DEPTH_MAX);
        let count = measured.rows.len();
        let report = walk(repo, &self.outlines, &self.regions, measured.rows, depth)?;
        Ok(Verdict {
            text: measured
                .unsearched
                .after(report.render(count, depth, compact, false)),
            breaches: measured.shapes.iter().flat_map(limits::breaches).collect(),
        })
    }
}

fn location(place: &Place) -> String {
    format!(
        "{}:{} {}",
        echoed(&place.path),
        place.line,
        echoed(place.within.as_deref().unwrap_or(""))
    )
}

pub(super) fn walk(
    repo: &Repo,
    outlines: &Outlines,
    regions: &CodeRegions,
    rows: Vec<Row>,
    depth: usize,
) -> Result<Impact> {
    let mut report = Impact::default();
    let mut heritage = Heritage::default();
    let mut seen = BTreeSet::new();
    let mut layer = Vec::new();
    for (root, row) in rows.into_iter().take(ROWS_MAX).enumerate() {
        seen.insert((root, key(&row.definition)));
        let start = label(&row.definition);
        report.roots.push(start.clone());
        let paths = Routes(BTreeMap::from([(root, vec![start])]));
        layer.push((row, paths));
    }
    for level in 1..=depth {
        let mut shown_here = 0;
        let mut next = BTreeMap::<Key, (Definition, Routes)>::new();
        let mut cache = HashMap::new();
        for (row, paths) in layer {
            report.weak += row.tests.by_name.len() + row.used.by_name.len();
            report.aliases += row.tests.renamed.len() + row.used.renamed.len();
            let via = if level == 1 {
                String::new()
            } else {
                format!(" via {}", echoed(&row.definition.name))
            };
            for test in &row.tests.confirmed {
                if report.checks.len() < 5 {
                    report.checks.push(format!("Test{via}  {}", location(test)));
                }
                let step = format!("{}:{}", shown(&test.path), test.line);
                report
                    .tests
                    .entry(test.path.clone())
                    .or_default()
                    .extend(&paths, &step);
            }
            for place in &row.used.confirmed {
                report.sources.insert(place.path.clone());
                if shown_here < 5 {
                    shown_here += 1;
                    let relation = heritage
                        .relation(repo, &row.definition, place)
                        .unwrap_or("Used by");
                    report
                        .links
                        .push(format!("{relation}  {}{via}", location(place)));
                } else {
                    report.omitted += 1;
                }
            }
            if level == depth {
                continue;
            }
            if row.used.confirmed.len() > CHAIN_HITS_MAX {
                report.skipped += row.used.confirmed.len();
                continue;
            }
            for place in &row.used.confirmed {
                let outline = match cache.entry(place.path.clone()) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(outlines.of(repo, &place.path)?)
                    }
                };
                let Some(def) = heritage
                    .owner(repo, &row.definition, place, outline)
                    .or_else(|| caller(outline, place))
                else {
                    report.skipped += 1;
                    continue;
                };
                let id = key(&def);
                if next.len() >= CHAIN_NAMES_MAX && !next.contains_key(&id) {
                    report.skipped += 1;
                    continue;
                }
                let step = label(&def);
                let fresh = Routes(
                    paths
                        .0
                        .iter()
                        .filter(|(root, _)| seen.insert((**root, id.clone())))
                        .map(|(&root, route)| (root, route.clone()))
                        .collect(),
                );
                if !fresh.0.is_empty() {
                    next.entry(id)
                        .or_insert_with(|| (def, Routes::default()))
                        .1
                        .extend(&fresh, &step);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        let (defs, routes): (Vec<_>, Vec<_>) = next.into_values().unzip();
        let (mut rows, found) = rows_of(repo, outlines, regions, &defs, vec![])?;
        demote_ambiguous(&mut rows, &found);
        layer = rows.into_iter().zip(routes).collect();
    }
    Ok(report)
}

pub(super) fn preview(
    review: &Review,
    repo: &Repo,
    defs: &[Definition],
    depth: usize,
    compact: bool,
) -> Result<String> {
    let depth = depth.clamp(1, CHAIN_DEPTH_MAX);
    let (mut rows, found) = rows_of(repo, &review.outlines, &review.regions, defs, vec![])?;
    demote_ambiguous(&mut rows, &found);
    let report = walk(repo, &review.outlines, &review.regions, rows, depth)?;
    Ok(report.render(defs.len(), depth, compact, true))
}

impl Impact {
    /// Test files the changed definition at `root` reaches, in path order.
    pub(super) fn tests_of(&self, root: usize) -> Vec<&str> {
        self.tests
            .iter()
            .filter(|(_, routes)| routes.0.contains_key(&root))
            .map(|(path, _)| path.as_str())
            .collect()
    }

    /// Caller sites the walk could not resolve or capped.
    pub(super) fn unfollowed(&self) -> usize {
        self.skipped
    }

    pub(super) fn context(self) -> Vec<String> {
        let mut lines = self.links;
        lines.extend(self.checks);
        if self.omitted > 0 {
            lines.push(format!("{} more source references omitted", self.omitted));
        }
        if self.skipped > 0 || self.aliases > 0 || self.weak > 0 {
            lines.push(format!(
                "Not followed: {} name-only, {} aliases, {} unresolved or capped",
                self.weak, self.aliases, self.skipped
            ));
        }
        lines
    }

    fn render(self, count: usize, depth: usize, compact: bool, preview: bool) -> String {
        let subject = if preview { "Proposed" } else { "Changed" };
        let shown_count = count.min(ROWS_MAX);
        let mut lines = vec![
            format!("{subject} definitions considered: {shown_count} of {count} (depth {depth})"),
            "Advisory only. Each hop uses names in the same file or an importing file. Dynamic calls and aliases may be missed.".into(),
            format!("Not followed: {} name-only references, {} renamed imports, {} unresolved or capped caller sites", self.weak, self.aliases, self.skipped),
        ];
        if preview {
            lines.extend(
                self.roots
                    .iter()
                    .map(|name| format!("Before editing  {name}")),
            );
            if !compact {
                lines.extend(self.links);
                if self.omitted > 0 {
                    lines.push(format!("{} more source references omitted", self.omitted));
                }
            }
        }
        let linked: BTreeSet<_> = self
            .tests
            .values()
            .flat_map(|routes| routes.0.keys().copied())
            .collect();
        let mut files: Vec<_> = self.tests.into_iter().collect();
        files.sort_by_key(|(_, paths)| (paths.closest(), Reverse(paths.0.len())));
        lines.push(format!("Suggested test files ({})", files.len()));
        for (path, routes) in files {
            lines.push(format!(
                "  {}  distance {}  {} {}",
                shown(&path),
                routes.closest(),
                if preview { "proposed" } else { "changed" },
                routes.0.len()
            ));
            if !compact {
                for path in routes.0.values() {
                    lines.push(format!("    {}", path.join(" -> ")));
                }
            }
        }
        lines.push(format!(
            "{subject} definitions without a suggested test ({})",
            self.roots.len() - linked.len()
        ));
        for (index, name) in self.roots.iter().enumerate() {
            if !linked.contains(&index) {
                lines.push(format!("  {name}"));
            }
        }
        lines.push(format!("Source files with uses ({})", self.sources.len()));
        lines.extend(self.sources.iter().map(|file| format!("  {}", shown(file))));
        lines.join("\n")
    }
}
