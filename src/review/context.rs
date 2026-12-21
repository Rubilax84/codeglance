//! Bounded dependencies around the first search result. Reuse review's import and
//! shadowing checks. Walk the same bounded routes as pre-edit impact.
use super::evidence::names_judged;
use super::{Imports, impact, row, rows_of, uses};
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

pub(crate) fn render(
    repo: &Repo,
    outlines: &Outlines,
    hit: &Hit,
    query: &str,
    depth: usize,
    seen: &[String],
    issued: &mut crate::tools::Delivery,
) -> Result<String> {
    let Some(root) = definition(repo, outlines, hit)? else {
        return Ok("No matching declaration for context".into());
    };
    let bytes = repo.read(&root.path)?;
    issued.paths.push(root.path.clone());
    let body = Body::cut(root, &bytes);
    let mut terms = crate::lexical::words(query);
    terms.truncate(64);
    let source = excerpt(&body, &terms);
    let partial = body.lines.len() > MAX_LINES
        || body.lines.iter().map(|s| s.chars().count()).sum::<usize>() > MAX_CHARS;
    let full = body.receipt(&bytes, false);
    // Different windows of a long declaration must not suppress each other.
    let id = if partial {
        crate::hash::sha256(format!("{full}\n{}", source.join("\n")).as_bytes())[..20].to_owned()
    } else {
        full.clone()
    };
    let mut lines = vec![format!("Implementation  {id}")];
    if seen.contains(&id) || seen.contains(&full) {
        lines.push("  Unchanged".into());
    } else {
        issued.ids.push(id);
        lines.extend(source);
    }
    let regions = CodeRegions::new(
        Box::new(DiskRegions::new(&CacheDir::of(repo.root()))),
        Outliners::code(),
    );
    match links(repo, outlines, &regions, &body, depth, &terms, issued) {
        Ok(graph) => lines.extend(graph),
        Err(_) => lines.push("Related symbols unavailable".to_owned()),
    }
    Ok(lines.join("\n"))
}

fn links(
    repo: &Repo,
    outlines: &Outlines,
    regions: &CodeRegions,
    body: &Body,
    depth: usize,
    terms: &[String],
    issued: &mut crate::tools::Delivery,
) -> Result<Vec<String>> {
    let root = &body.definition;
    let mut direct = dependencies(repo, outlines, regions, body)?;
    direct.sort_by_key(|d| std::cmp::Reverse(relevance(&d.name, terms)));
    direct.truncate(LINKS);
    let mut definitions = vec![root.clone()];
    definitions.extend(
        direct
            .iter()
            .filter(|d| matches!(d.kind.label(), "interface" | "trait" | "class" | "type"))
            .take(2)
            .cloned(),
    );
    let (mut rows, found) = rows_of(repo, outlines, regions, &definitions, Vec::new())?;
    impact::demote_ambiguous(&mut rows, &found);
    let extras = super::related::companions(repo, &rows[0], &rows[1..]);
    rows.truncate(1);
    let mut lines = Vec::new();
    let mut visited = BTreeSet::from([(root.path.clone(), root.line)]);
    for d in &direct {
        visited.insert((d.path.clone(), d.line));
        lines.push(format!("Depends on  {}", location(d)));
    }
    if depth >= 2 {
        let mut remaining = LINKS;
        for d in direct
            .iter()
            .filter(|d| matches!(d.kind.label(), "function" | "method"))
            .take(2)
        {
            if remaining == 0 {
                break;
            }
            let Ok(bytes) = repo.read(&d.path) else {
                continue;
            };
            let next = Body::cut(d.clone(), &bytes);
            let Ok(mut hops) = dependencies(repo, outlines, regions, &next) else {
                continue;
            };
            hops.sort_by_key(|h| std::cmp::Reverse(relevance(&h.name, terms)));
            for h in hops {
                if !visited.insert((h.path.clone(), h.line)) {
                    continue;
                }
                lines.push(format!("Via {}  {}", echoed(&d.name), location(&h)));
                remaining -= 1;
                if remaining == 0 {
                    break;
                }
            }
        }
    }
    if issued.task {
        lines.extend(task_sources(repo, &direct, &rows[0], issued));
    }
    lines.extend(impact::walk(repo, outlines, regions, rows, depth)?.context());
    if lines.is_empty() {
        lines.push("No confirmed links found".into());
    }
    lines.extend(extras);
    Ok(lines)
}

// Examine usage sites only in the selected file. A referenced declaration
// must be local or imported, and unambiguous among the reachable candidates.
fn dependencies(
    repo: &Repo,
    outlines: &Outlines,
    regions: &CodeRegions,
    body: &Body,
) -> Result<Vec<Definition>> {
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
    // A method called on a value is judged by its type too, which the body
    // may never name.
    let judged = by_name.values().flatten().flat_map(names_judged).collect();
    let found = uses::find_in(repo, outlines, regions, &judged, [root.path.as_str()])?;
    let mut links = BTreeMap::new();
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
            links.insert((line, location(d)), d.clone());
        }
    }
    Ok(links.into_values().collect())
}

// Include bounded, numbered excerpts only for graph-confirmed neighbors.
// These are incomplete and never earn a full read receipt.
fn task_sources(
    repo: &Repo,
    direct: &[Definition],
    row: &super::Row,
    issued: &mut crate::tools::Delivery,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut left = 2000;
    let mut show = |role: &str, path: &str, start: usize, end: usize, count: usize| {
        if left == 0 {
            return;
        }
        let Ok(bytes) = repo.read(path) else { return };
        let text = String::from_utf8_lossy(&bytes);
        let mut shown = 0;
        for (i, line) in text
            .lines()
            .enumerate()
            .skip(start.saturating_sub(1))
            .take(count)
        {
            if i >= end || left == 0 {
                break;
            }
            if shown == 0 {
                issued.paths.push(path.to_owned());
                out.push(format!("{role} excerpt  {}:{start}", echoed(path)));
            }
            let n = left.min(220);
            out.push(format!("  {} | {}", i + 1, cut(line, n)));
            left = left.saturating_sub(line.chars().count().min(n));
            shown += 1;
        }
        if shown > 0 && start + shown <= end {
            out.push("  …".into());
        }
    };
    if let Some(test) = row.tests.confirmed.first() {
        show(
            "Test",
            &test.path,
            test.line.saturating_sub(1).max(1),
            test.line + 2,
            4,
        );
    }
    for d in direct
        .iter()
        .filter(|d| {
            matches!(
                d.kind.label(),
                "interface" | "trait" | "struct" | "class" | "type" | "enum"
            )
        })
        .take(1)
    {
        show("Type", &d.path, d.line, d.end_line, 6);
    }
    for d in direct
        .iter()
        .filter(|d| matches!(d.kind.label(), "function" | "method"))
        .take(2)
    {
        show("Helper", &d.path, d.line, d.end_line, 7);
    }
    out
}

fn location(d: &Definition) -> String {
    let owner = d
        .parent
        .as_ref()
        .map(|p| format!("{}.", echoed(p)))
        .unwrap_or_default();
    format!("{}:{} {owner}{}", echoed(&d.path), d.line, echoed(&d.name))
}

fn relevance(text: &str, terms: &[String]) -> usize {
    crate::lexical::words(text)
        .into_iter()
        .filter(|t| terms.contains(t))
        .collect::<BTreeSet<_>>()
        .len()
}

// Keep the signature and, when useful, a window around the best matching
// later line. Number original lines and mark every gap.
fn excerpt(body: &Body, terms: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut left = MAX_CHARS;
    let mut start = 0;
    if body.lines.len() > MAX_LINES {
        let scores = body
            .lines
            .iter()
            .map(|line| relevance(line, terms))
            .collect::<Vec<_>>();
        if let Some((i, score)) = scores
            .iter()
            .enumerate()
            .skip(1)
            .max_by_key(|(i, s)| (**s, std::cmp::Reverse(*i)))
            && *score > 0
            && i >= MAX_LINES
        {
            start = i.saturating_sub(10).min(body.lines.len() - (MAX_LINES - 6));
        }
    }
    for (i, line) in body.lines.iter().enumerate() {
        if i == 5 && start > 5 {
            out.push("  …".into());
        }
        if (5..start).contains(&i) {
            continue;
        }
        if left == 0 || out.len() == MAX_LINES {
            out.push("  …".into());
            break;
        }
        out.push(format!(
            "  {} | {}",
            body.definition.line + i,
            cut(line, left)
        ));
        left = left.saturating_sub(line.chars().count());
    }
    if body.more > 0 && out.last().is_some_and(|s| s != "  …") {
        out.push("  …".into());
    }
    out
}

fn definition(repo: &Repo, outlines: &Outlines, hit: &Hit) -> Result<Option<Definition>> {
    let outline = outlines.of(repo, &hit.path)?;
    let wanted = Wanted::parse(&hit.span.name);
    let mut matches = find::matches(wanted.name, &hit.path, &outline.symbols)
        .into_iter()
        .filter(|d| {
            wanted.is(d)
                && d.kind.label() == hit.span.kind
                && (hit.span.start_line..=hit.span.end_line).contains(&d.line)
        });
    let first = matches.next();
    ensure!(matches.next().is_none(), "ambiguous declaration");
    Ok(first)
}

// Only inspect the candidate's usage sites. Never scan the whole repository
// for a ranking hint, and don't infer links from comments or string literals.
pub(crate) fn references(repo: &Repo, outlines: &Outlines, from: &Hit, to: &Hit) -> Result<bool> {
    let (Some(source), Some(target)) = (
        definition(repo, outlines, from)?,
        definition(repo, outlines, to)?,
    ) else {
        return Ok(false);
    };
    let regions = CodeRegions::new(
        Box::new(DiskRegions::new(&CacheDir::of(repo.root()))),
        Outliners::code(),
    );
    let found = uses::find_in(
        repo,
        outlines,
        &regions,
        &BTreeSet::from([target.name.as_str()]),
        [source.path.as_str()],
    )?;
    let imports = Imports::standard(repo, &regions);
    let r = row(&target, &found, &imports, None);
    Ok(r.used
        .confirmed
        .iter()
        .any(|p| (source.line..=source.end_line).contains(&p.line)))
}
