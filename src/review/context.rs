//! Direct edges around the first search result. Reuse review's import and
//! shadowing checks. Only tests may follow a second edge through a caller.
use super::{Imports, Place, impact, row, rows_of, uses};
use crate::body::{Body, Wanted};
use crate::cache_dir::CacheDir;
use crate::find::{self, Definition};
use crate::named::words;
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::regions::{CodeRegions, DiskRegions};
use crate::repo::Repo;
use crate::search::Hit;
use crate::shown::{cut, echoed};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

const LINKS: usize = 5;
const MAX_LINES: usize = 40;
const MAX_CHARS: usize = 2800;

pub(crate) fn render(repo: &Repo, outlines: &Outlines, hit: &Hit) -> Result<String> {
    let outline = outlines.of(repo, &hit.path)?;
    let wanted = Wanted::parse(&hit.span.name);
    let mut matches = find::matches(wanted.name, &hit.path, &outline.symbols)
        .into_iter()
        .filter(|d| {
            wanted.is(d)
                && d.kind.label() == hit.span.kind
                && (hit.span.start_line..=hit.span.end_line).contains(&d.line)
        });
    let Some(root) = matches.next() else {
        return Ok("No matching declaration for context".into());
    };
    ensure!(matches.next().is_none(), "ambiguous declaration");
    let bytes = repo.read(&root.path)?;
    let body = Body::cut(root, &bytes);
    let mut lines = vec!["Implementation".to_owned()];
    let mut left = MAX_CHARS;
    for (i, line) in body.lines.iter().enumerate() {
        if left == 0 || i == MAX_LINES {
            lines.push("  …".to_owned());
            break;
        }
        lines.push(format!(
            "  {} | {}",
            body.definition.line + i,
            cut(line, left)
        ));
        left = left.saturating_sub(line.chars().count());
    }
    let regions = CodeRegions::new(
        Box::new(DiskRegions::new(&CacheDir::of(repo.root()))),
        Outliners::code(),
    );
    match links(repo, outlines, &regions, &body) {
        Ok(graph) => lines.extend(graph),
        Err(_) => lines.push("Related symbols unavailable".to_owned()),
    }
    Ok(lines.join("\n"))
}

fn place(p: &Place) -> String {
    format!(
        "{}:{} {}",
        echoed(&p.path),
        p.line,
        echoed(p.within.as_deref().unwrap_or(""))
    )
}

fn links(
    repo: &Repo,
    outlines: &Outlines,
    regions: &CodeRegions,
    body: &Body,
) -> Result<Vec<String>> {
    let root = &body.definition;
    let (mut rows, found) = rows_of(
        repo,
        outlines,
        regions,
        std::slice::from_ref(root),
        Vec::new(),
    )?;
    impact::demote_ambiguous(&mut rows, &found);
    let direct = &rows[0];
    let mut lines = Vec::new();
    for link in dependencies(repo, outlines, regions, body)? {
        lines.push(format!("Depends on  {link}"));
    }
    let mut callers = Vec::new();
    for p in direct.used.confirmed.iter().take(LINKS) {
        lines.push(format!("Used by  {}", place(p)));
        if let Some(d) = impact::caller(&outlines.of(repo, &p.path)?, p)
            && d != *root
            && !callers.contains(&d)
        {
            callers.push(d);
        }
    }
    let mut tests = BTreeSet::new();
    for p in direct.tests.confirmed.iter().take(LINKS) {
        if tests.insert(place(p)) {
            lines.push(format!("Test  {}", place(p)));
        }
    }
    if tests.len() < LINKS && !callers.is_empty() {
        let (mut next, found) = rows_of(repo, outlines, regions, &callers, Vec::new())?;
        impact::demote_ambiguous(&mut next, &found);
        for row in next {
            for test in row.tests.confirmed {
                if tests.len() == LINKS {
                    break;
                }
                if tests.insert(place(&test)) {
                    lines.push(format!(
                        "Test via {}  {}",
                        echoed(&row.definition.name),
                        place(&test)
                    ));
                }
            }
        }
    }
    if lines.is_empty() {
        lines.push("No confirmed links found".into());
    }
    Ok(lines)
}

// Examine usage sites only in the selected file. A referenced declaration
// must be local or imported, and unambiguous among the reachable candidates.
fn dependencies(
    repo: &Repo,
    outlines: &Outlines,
    regions: &CodeRegions,
    body: &Body,
) -> Result<Vec<String>> {
    let root = &body.definition;
    let names = body
        .lines
        .iter()
        .flat_map(|line| words(line).map(|(_, name)| name))
        .collect();
    let found = uses::find_in(repo, outlines, regions, &names, [root.path.as_str()])?;
    let Some(facts) = found.files.get(&root.path) else {
        return Ok(Vec::new());
    };
    let imports = Imports::standard(repo, regions);
    let mut by_name = BTreeMap::<String, Vec<Definition>>::new();
    for (path, _) in repo.files().filter(|(p, _)| outlines.defines(p)) {
        if path != root.path && !imports.imports(&root.path, facts, path) {
            continue;
        }
        for d in find::matches("", path, &outlines.of(repo, path)?.symbols) {
            if d != *root && names.contains(d.name.as_str()) {
                by_name.entry(d.name.clone()).or_default().push(d);
            }
        }
    }
    let mut links = BTreeSet::new();
    for candidates in by_name.values() {
        let mut rows: Vec<_> = candidates
            .iter()
            .map(|d| row(d, &found, &imports, None))
            .collect();
        impact::demote_ambiguous(&mut rows, &found);
        let mut matched = rows.iter().filter_map(|r| {
            let p = r
                .used
                .confirmed
                .iter()
                .chain(&r.tests.confirmed)
                .find(|p| (root.line..=root.end_line).contains(&p.line))?;
            Some((p.line, &r.definition))
        });
        if let Some((line, d)) = matched.next()
            && matched.next().is_none()
        {
            let owner = d
                .parent
                .as_ref()
                .map(|p| format!("{}.", echoed(p)))
                .unwrap_or_default();
            links.insert((
                line,
                format!("{}:{} {owner}{}", echoed(&d.path), d.line, echoed(&d.name)),
            ));
        }
    }
    Ok(links.into_iter().take(LINKS).map(|(_, s)| s).collect())
}
