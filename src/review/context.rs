//! Bounded dependencies around the first search result. Reuse review's import and
//! shadowing checks. Walk the same bounded routes as pre-edit impact.
use super::links::Links;
use super::{impact, rows_of};
use crate::body::{Body, Wanted};
use crate::cache_dir::CacheDir;
use crate::find::{self, Definition};
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::regions::{CodeRegions, DiskRegions};
use crate::repo::Repo;
use crate::search::Hit;
use crate::shown::{cut, echoed};
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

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
    match related(repo, outlines, &regions, &body, depth, &terms, issued) {
        Ok(graph) => lines.extend(graph),
        Err(_) => lines.push("Related symbols unavailable".to_owned()),
    }
    Ok(lines.join("\n"))
}

fn related(
    repo: &Repo,
    outlines: &Outlines,
    regions: &CodeRegions,
    body: &Body,
    depth: usize,
    terms: &[String],
    issued: &mut crate::tools::Delivery,
) -> Result<Vec<String>> {
    let root = &body.definition;
    let links = Links::new(repo, outlines, regions);
    let mut direct = links.dependencies(body)?;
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
            let Ok(mut hops) = links.dependencies(&next) else {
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

// Only inspect the candidate's usage sites: a ranking hint never scans the
// repository's text. Don't infer links from comments or string literals.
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
    Links::new(repo, outlines, &regions).uses(&source, &target)
}
