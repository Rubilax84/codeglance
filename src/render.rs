//! The tools' answers as compact plain text: fewer tokens than JSON. Every
//! path and name in them is `shown`: a name a repository chose could start
//! a line of the answer that reads as the tool's own.

use crate::body::Body;
use crate::chunk::Span;
use crate::find::Definition;
use crate::nx::Project;
use crate::outline::members::{self, Members};
use crate::outline::{BINARY, LARGE, Note, Outline, Symbol, SymbolKind, UNREADABLE};
use crate::outlines::MAX_PARSE_BYTES;
use crate::scope::Scope;
use crate::search::Hit;
use crate::shown::{echoed, shown};
use crate::similar::{FLOOR, Report};
use crate::unsearched::named;

/// The languages whose code is outlined, named when there is none to answer about.
pub const OUTLINED: &str = "TypeScript, JavaScript, Rust, Python, Go, Java, Vue, Svelte or Astro";

/// No answer is longer than this many lines plus one saying what is left.
pub const MAX_LINES: usize = 400;
const INDENT: &str = "  ";
const SYMBOL_SEPARATOR: &str = "; ";
const COLUMN_GAP: &str = "  ";
/// Said under the outline of a file that did not parse cleanly.
pub const PARSE_ERRORS: &str = "parse errors: outline may be incomplete";
/// Said under a map with such files, before their names.
const PARSE_ERRORS_IN: &str = "parse errors, outlines may be incomplete:";

pub fn projects(projects: &[Project]) -> String {
    if projects.is_empty() {
        return "no project.json here: map_project takes a directory as well".to_owned();
    }
    let lines = projects
        .iter()
        .map(|p| {
            let mut line = [
                shown(&p.name),
                shown_dir(&p.root),
                format!("[{}]", shown(&p.tags.join(", "))),
            ]
            .join(COLUMN_GAP);
            if let Some(alias) = &p.alias {
                line.push_str(COLUMN_GAP);
                line.push_str(&shown(alias));
            }
            line
        })
        .collect();
    capped(None, lines, 0)
}

/// `rows` are the first files of the scope; `unseen` counts the rest.
pub fn project_map(scope: &Scope, rows: &[(String, Outline)], unseen: usize) -> String {
    let header = map_header(scope, rows.len() + unseen);
    let lines = rows
        .iter()
        .map(|(path, outline)| {
            let exported = outline.symbols.iter().filter(|s| s.exported);
            map_line(scope, path, outline, "", exported)
        })
        .collect();
    let broken: Vec<String> = rows
        .iter()
        .filter(|(_, outline)| outline.parse_errors)
        .map(|(path, _)| relative_to(scope, path).to_owned())
        .collect();
    let map = capped(Some(header), lines, unseen);
    match broken.is_empty() {
        true => map,
        false => format!("{map}\n{PARSE_ERRORS_IN} {}", named(&broken)),
    }
}

pub fn file_outline(outline: &Outline) -> String {
    file_outline_styled(outline, false)
}

/// Compact outline: `start-end` (one number when equal), visibility, kind,
/// and exact signature/name; preserves notes, limits and parse warnings.
pub fn file_outline_compact(outline: &Outline) -> String {
    file_outline_styled(outline, true)
}

fn file_outline_styled(outline: &Outline, compact: bool) -> String {
    let mut lines = Vec::new();
    let notes: Vec<&Note> = outline.notes.iter().collect();
    trees(&outline.symbols, &notes, 0, compact, &mut lines);
    let footer = match outline.parsed_as.as_str() {
        BINARY => {
            if compact {
                "binary".to_owned()
            } else {
                "binary file".to_owned()
            }
        }
        LARGE => {
            if compact {
                format!("too large (>{} MiB)", MAX_PARSE_BYTES >> 20)
            } else {
                format!("too large to outline: over {} MiB", MAX_PARSE_BYTES >> 20)
            }
        }
        UNREADABLE => {
            if compact {
                "unreadable".to_owned()
            } else {
                "unreadable: not a regular file now, or not readable".to_owned()
            }
        }
        _ => format!("{} lines", outline.lines),
    };
    let mut text = capped(None, lines, 0);
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(&footer);
    if outline.parse_errors {
        text.push('\n');
        text.push_str(PARSE_ERRORS);
    }
    text
}

pub fn definitions(name: &str, found: &[Definition], total: usize) -> String {
    if found.is_empty() {
        return format!("no definition of `{}`", echoed(name));
    }
    let lines = found
        .iter()
        .map(|d| format!("{}:{}{COLUMN_GAP}{}", shown(&d.path), d.line, described(d)))
        .collect();
    capped(None, lines, total - found.len())
}

/// No definition is named exactly `asked`: those whose name starts with
/// `name`, as find_symbol lists them.
pub fn no_exact(asked: &str, name: &str, found: &[Definition], total: usize) -> String {
    let asked = echoed(asked);
    if found.is_empty() {
        return format!("no definition of `{asked}`");
    }
    format!(
        "no definition named exactly `{asked}`; these start with `{}`:\n{}",
        echoed(name),
        definitions(name, found, total)
    )
}

/// `no_exact` in one line, among the answers of several names: how many
/// definitions start with the name, not where.
pub fn no_exact_line(asked: &str, total: usize) -> String {
    let asked = echoed(asked);
    match total {
        0 => format!("no definition of `{asked}`"),
        _ => format!("no definition named exactly `{asked}`; {total} start with it: find_symbol"),
    }
}

/// Each definition as `path:start-end  kind  name`, then its lines
/// numbered; then where the `hidden` ones are, of `left` not shown, and how
/// to read one of them.
pub fn bodies(bodies: &[Body], hidden: &[Definition], left: usize) -> String {
    bodies_with_receipts(bodies, hidden, left, &[], &[], false)
}

pub(crate) fn bodies_with_receipts(
    bodies: &[Body],
    hidden: &[Definition],
    left: usize,
    receipts: &[String],
    seen: &[String],
    show_ids: bool,
) -> String {
    let mut blocks: Vec<String> = bodies
        .iter()
        .enumerate()
        .map(|(i, b)| body(b, receipts.get(i), seen, show_ids))
        .collect();
    if left > 0 {
        let name = &bodies[0].definition.name;
        blocks.push(format!(
            "… {left} more of that name, not shown:\n{}\n\
             Read one by its path: target (`--in <dir-or-file>` on the command line), \
             or `Class.method`.",
            definitions(name, hidden, left)
        ));
    }
    blocks.join("\n\n")
}

fn body(body: &Body, receipt: Option<&String>, seen: &[String], show_ids: bool) -> String {
    let d = &body.definition;
    let header = format!(
        "{}:{}-{}{COLUMN_GAP}{}",
        shown(&d.path),
        d.line,
        d.end_line,
        described(d)
    );
    let mut lines = vec![header];
    if let Some(id) = receipt {
        if seen.contains(id) {
            return format!("{}  Unchanged", lines[0]);
        }
        if show_ids {
            lines.push(format!("Implementation  {id}"));
        }
    }
    lines.extend(
        body.lines
            .iter()
            .enumerate()
            .map(|(at, text)| format!("{}\t{text}", d.line + at)),
    );
    if body.more > 0 {
        lines.push(format!(
            "… {} more lines to L{}: read them, or read_symbol one method of it",
            body.more, d.end_line
        ));
    }
    lines.join("\n")
}

/// `kind  name  (in Parent)  (declared at L4)`.
fn described(d: &Definition) -> String {
    let mut text = format!("{}{COLUMN_GAP}{}", d.kind.label(), shown(&d.name));
    if let Some(parent) = &d.parent {
        text.push_str(&format!("{COLUMN_GAP}(in {})", shown(parent)));
    }
    text.push_str(&declared(d.name_line));
    text
}

/// `path:start-end  kind  name  score`, then how many files were left out.
pub fn search_hits(hits: &[Hit], unindexed: usize) -> String {
    let mut lines: Vec<String> = hits
        .iter()
        .map(|hit| {
            let span = &hit.span;
            format!(
                "{}:{}-{}{COLUMN_GAP}{}{COLUMN_GAP}{}{COLUMN_GAP}{:.3}",
                shown(&hit.path),
                span.start_line,
                span.end_line,
                shown(&span.kind),
                shown(&span.name),
                hit.score
            )
        })
        .collect();
    if unindexed > 0 {
        let files = if unindexed == 1 { "file" } else { "files" };
        lines.push(format!(
            "{unindexed} {files} not indexed yet: run `codeglance index`"
        ));
    }
    if lines.is_empty() {
        return format!("no code to search here ({OUTLINED})");
    }
    lines.join("\n")
}

/// Grouped by file, since a review walks a diff file by file and a path
/// repeated on every line was half of the output: the file once, then
/// each chunk that has a neighbour as `  start-end name`, then each
/// neighbour as `    0.87 path:start-end name`, its path as `./file` when
/// it shares the chunk's directory.
pub fn similar(report: &Report) -> String {
    let (findings, unindexed) = (&report.findings, report.unindexed);
    let mut lines = Vec::new();
    let mut file = None;
    for finding in findings.iter().filter(|f| !f.neighbours.is_empty()) {
        if file != Some(finding.path.as_str()) {
            lines.push(shown(&finding.path));
            file = Some(finding.path.as_str());
        }
        lines.push(format!("{INDENT}{}", lines_and_name(&finding.span)));
        for hit in &finding.neighbours {
            let path = shown(&beside(&finding.path, &hit.path));
            let at = lines_and_name(&hit.span);
            lines.push(format!("{INDENT}{INDENT}{:.2} {path}:{at}", hit.score));
        }
    }
    if lines.is_empty() {
        lines.push(match findings.len() {
            0 => format!("no chunk of code to compare ({OUTLINED})"),
            1 => format!("nothing similar (cos {FLOOR:.2} or more) to the 1 chunk"),
            n => format!("nothing similar (cos {FLOOR:.2} or more) to any of {n} chunks"),
        });
    }
    if unindexed > 0 {
        let files = if unindexed == 1 { "file" } else { "files" };
        lines.push(format!(
            "{unindexed} {files} not indexed yet: run `codeglance index`"
        ));
    }
    lines.join("\n")
}

fn lines_and_name(span: &Span) -> String {
    format!(
        "{}-{} {}",
        span.start_line,
        span.end_line,
        shown(&span.name)
    )
}

/// `other` as `./name` when it is in `path`'s directory, whole otherwise.
fn beside(path: &str, other: &str) -> String {
    let (dir, name) = split_directory(other);
    if dir == split_directory(path).0 {
        format!("./{name}")
    } else {
        other.to_owned()
    }
}

fn split_directory(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The kinds whose line says what they hold: a type spread over `impl`s
/// is read whole by its count, not by its pieces.
const SUMMED: &[SymbolKind] = &[SymbolKind::Class, SymbolKind::Struct, SymbolKind::Impl];

/// `symbols`, siblings at `depth`, each with what it holds when it is a
/// class, a struct or an `impl` that holds anything, then its children
/// and the `notes` inside it under it. A note stands under the innermost
/// definition whose lines hold it, or among the siblings when none does.
fn trees(
    symbols: &[Symbol],
    notes: &[&Note],
    depth: usize,
    compact: bool,
    lines: &mut Vec<String>,
) {
    let members = members::of_siblings(symbols);
    let holds =
        |symbol: &Symbol, note: &Note| (symbol.start_line..=symbol.end_line).contains(&note.line);
    let mut loose = notes
        .iter()
        .filter(|note| !symbols.iter().any(|symbol| holds(symbol, note)))
        .peekable();
    let indent = if compact { " " } else { INDENT };
    for (at, symbol) in symbols.iter().enumerate() {
        while let Some(note) = loose.next_if(|note| note.line < symbol.start_line) {
            lines.push(note_label(note, depth, compact));
        }
        let held = match members.get(&at) {
            Some(held) if SUMMED.contains(&symbol.kind) && *held != Members::default() => {
                if compact {
                    format!(" {}", summary_compact(symbol.kind, *held))
                } else {
                    format!("{COLUMN_GAP}{}", summary(symbol.kind, *held))
                }
            }
            _ => String::new(),
        };
        let label = if compact {
            symbol_label_compact(symbol)
        } else {
            let export = if symbol.exported { "export " } else { "" };
            format!("{export}{}", symbol_label(symbol))
        };
        lines.push(format!("{}{label}{held}", indent.repeat(depth)));
        let inside: Vec<&Note> = (notes.iter().copied())
            .filter(|note| holds(symbol, note))
            .collect();
        trees(&symbol.children, &inside, depth + 1, compact, lines);
    }
    lines.extend(loose.map(|note| note_label(note, depth, compact)));
}

/// `SAFETY L42: the buffer was checked above` (or `42 SAFETY: ...` in compact mode).
fn note_label(note: &Note, depth: usize, compact: bool) -> String {
    let text = match note.text.is_empty() {
        true => String::new(),
        false => format!(": {}", shown(&note.text)),
    };
    if compact {
        return format!(
            "{}{} {}{text}",
            " ".repeat(depth),
            note.line,
            note.marker.label()
        );
    }
    format!(
        "{}{} L{}{text}",
        INDENT.repeat(depth),
        note.marker.label(),
        note.line
    )
}

/// `48f 95m 14i` for a type, `3m` for an `impl`.
fn summary_compact(kind: SymbolKind, held: Members) -> String {
    if kind == SymbolKind::Impl {
        return format!("{}m", held.methods);
    }
    let injects = match held.injects {
        0 => String::new(),
        n => format!(" {n}i"),
    };
    format!("{}f {}m{injects}", held.fields, held.methods)
}

/// `48 fields, 95 methods, 14 injects` for a type, `3 methods` for an
/// `impl`; no injects said when there are none.
fn summary(kind: SymbolKind, held: Members) -> String {
    let count = |n: usize, one: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    };
    let methods = count(held.methods, "method");
    if kind == SymbolKind::Impl {
        return methods;
    }
    let injects = match held.injects {
        0 => String::new(),
        n => format!(", {}", count(n, "inject")),
    };
    format!("{}, {methods}{injects}", count(held.fields, "field"))
}

/// `12-98 export @Component class OrdersPage` (one line number if start == end).
fn symbol_label_compact(symbol: &Symbol) -> String {
    let range = line_range(symbol.start_line, symbol.end_line);
    let export = if symbol.exported { "export " } else { "" };
    let decorator = symbol
        .decorator
        .as_ref()
        .map(|d| format!("{} ", shown(d)))
        .unwrap_or_default();
    let kind = symbol.kind.label();
    let what = match symbol.kind == SymbolKind::Constructor && symbol.name == kind {
        true => kind.to_owned(),
        false => format!("{kind} {}", shown(&symbol.name)),
    };
    let at = symbol
        .name_line
        .map(|line| format!(" @{line}"))
        .unwrap_or_default();
    format!("{range} {export}{decorator}{what}{at}")
}

/// `start-end`, or just `start` when both endpoints are equal.
pub fn line_range(start: usize, end: usize) -> String {
    if start == end {
        start.to_string()
    } else {
        format!("{start}-{end}")
    }
}

/// `@Component class OrdersPage L12-98`; a constructor is not named twice.
fn symbol_label(symbol: &Symbol) -> String {
    let decorator = symbol
        .decorator
        .as_ref()
        .map(|d| format!("{} ", shown(d)))
        .unwrap_or_default();
    let kind = symbol.kind.label();
    let what = match symbol.kind == SymbolKind::Constructor && symbol.name == kind {
        true => kind.to_owned(),
        false => format!("{kind} {}", shown(&symbol.name)),
    };
    format!(
        "{decorator}{what} L{}-{}{}",
        symbol.start_line,
        symbol.end_line,
        declared(symbol.name_line)
    )
}

/// `  (declared at L116)` when the name is not on the first line.
fn declared(line: Option<usize>) -> String {
    line.map(|line| format!("{COLUMN_GAP}(declared at L{line})"))
        .unwrap_or_default()
}

fn length(outline: &Outline) -> String {
    match outline.parsed_as.as_str() {
        BINARY => "binary".to_owned(),
        LARGE => "large".to_owned(),
        UNREADABLE => UNREADABLE.to_owned(),
        _ => outline.lines.to_string(),
    }
}

/// The first line of a project map: what it maps and how many files.
pub(crate) fn map_header(scope: &Scope, files: usize) -> String {
    match scope {
        Scope::Project(p) => format!(
            "project {}  {}  {files} files",
            shown(&p.name),
            shown_dir(&p.root)
        ),
        Scope::Dir(dir) => format!("dir {}  {files} files", shown_dir(dir)),
        Scope::File(path) => format!("file {}", shown(path)),
    }
}

/// A file's line of a project map: its path, its length, `extra` after
/// them when there is one, and `symbols`.
pub(crate) fn map_line<'s>(
    scope: &Scope,
    path: &str,
    outline: &Outline,
    extra: &str,
    symbols: impl Iterator<Item = &'s Symbol>,
) -> String {
    let relative = shown(relative_to(scope, path));
    let labels: Vec<String> = symbols.map(symbol_label).collect();
    let mut line = format!("{relative}{COLUMN_GAP}{}", length(outline));
    for part in [extra.to_owned(), labels.join(SYMBOL_SEPARATOR)] {
        if !part.is_empty() {
            line.push_str(COLUMN_GAP);
            line.push_str(&part);
        }
    }
    line
}

fn relative_to<'a>(scope: &Scope, path: &'a str) -> &'a str {
    match scope {
        Scope::File(_) => path,
        _ => match scope.dir() {
            "" => path,
            dir => path
                .strip_prefix(dir)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(path),
        },
    }
}

fn shown_dir(dir: &str) -> String {
    if dir.is_empty() {
        ".".to_owned()
    } else {
        shown(dir)
    }
}

/// Cuts `lines` at `MAX_LINES` and says how many were left out.
fn capped(header: Option<String>, mut lines: Vec<String>, unseen: usize) -> String {
    let cut = lines.len().saturating_sub(MAX_LINES);
    lines.truncate(MAX_LINES);
    let more = cut + unseen;
    if more > 0 {
        lines.push(format!("… {more} more (narrow the path)"));
    }
    header
        .into_iter()
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n")
}
