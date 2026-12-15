//! The pieces of a source file that are embedded, cut by lines along its
//! outline: one per top-level declaration, each with the comment right
//! above it - the plain words a question is most likely to share - and
//! one more per method of a class. A class's own chunk is all of its
//! lines, not its header alone: `class Proxy:` or `export class
//! $ZodAsyncError extends Error {` says nothing a question describing the
//! type could match, and a chunk of a line or three ranks below longer
//! code (#16). A container (an `impl` block, a module) declares nothing of
//! its own, so its chunk is its header: the whole of it again would only
//! repeat its methods' chunks and crowd them out.

use crate::outline::{BINARY, LARGE, Outline, Symbol, UNREADABLE};
use serde::{Deserialize, Serialize};

/// Raised whenever how a file is cut changes: it is part of every vector's key.
pub const CHUNKER_VERSION: u32 = 3;
/// The model reads 512 tokens, about 2 KB of code; a chunk's text is cut at
/// a line before this so the tokenizer is not handed a whole bundle.
pub const MAX_CHUNK_BYTES: usize = 4096;
/// The kind of the one chunk of a file that declares nothing.
pub const FILE_KIND: &str = "file";

/// Where a chunk is and what it is; lines are 1-based and inclusive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start_line: usize,
    pub end_line: usize,
    pub kind: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub span: Span,
    pub text: String,
}

/// The chunks of `source` at `path`, whose outline is `outline`. A file
/// without symbols is one chunk; binary, oversized and unreadable files
/// have none.
pub fn chunks(path: &str, outline: &Outline, source: &str) -> Vec<Chunk> {
    if [BINARY, LARGE, UNREADABLE].contains(&outline.parsed_as.as_str()) {
        return Vec::new();
    }
    let lines: Vec<&str> = source.lines().collect();
    let mut out = Vec::new();
    if outline.symbols.is_empty() {
        let name = path.rsplit('/').next().unwrap_or(path);
        push(&mut out, &lines, 1, lines.len(), FILE_KIND, name, None);
    }
    let mut floor = 0;
    for symbol in &outline.symbols {
        let kind = symbol.kind.label();
        let start = doc_start(&lines, symbol.start_line, floor);
        floor = symbol.end_line;
        let header_end = header_end(&lines, symbol);
        let end = match symbol.kind.is_container() {
            true => header_end,
            false => symbol.end_line,
        };
        push(&mut out, &lines, start, end, kind, &symbol.name, None);
        let context = name_line(&lines, symbol, header_end);
        let mut child_floor = symbol.start_line;
        for child in &symbol.children {
            let name = format!("{}.{}", symbol.name, child.name);
            let start = doc_start(&lines, child.start_line, child_floor);
            child_floor = child.end_line;
            let (end, kind) = (child.end_line, child.kind.label());
            push(&mut out, &lines, start, end, kind, &name, Some(context));
        }
    }
    out
}

/// The last line of `symbol` before its first member and that member's
/// comment (its first line when the member is on it); its last line when
/// it has no members.
fn header_end(lines: &[&str], symbol: &Symbol) -> usize {
    match symbol.children.first() {
        Some(first) => doc_start(lines, first.start_line, symbol.start_line)
            .saturating_sub(1)
            .max(symbol.start_line),
        None => symbol.end_line,
    }
}

/// The first line of the comment block that ends right above `start` (a
/// `/* */` block or a run of `//` lines), never reaching `floor`, the last
/// line of what comes before; `start` itself when there is none.
fn doc_start(lines: &[&str], start: usize, floor: usize) -> usize {
    let text = |line: usize| lines.get(line.wrapping_sub(1)).map_or("", |l| l.trim());
    let mut line = start.saturating_sub(1);
    if text(line).ends_with("*/") {
        while line > floor {
            if text(line).contains("/*") {
                return line;
            }
            line -= 1;
        }
        return start;
    }
    let mut first = start;
    while line > floor && text(line).starts_with("//") {
        first = line;
        line -= 1;
    }
    first
}

/// The header line that names `class`, past its decorators; its first line
/// when none does.
fn name_line<'a>(lines: &[&'a str], class: &Symbol, header_end: usize) -> &'a str {
    let header = slice(lines, class.start_line, header_end);
    header
        .iter()
        .find(|line| line.contains(class.name.as_str()))
        .or(header.first())
        .copied()
        .unwrap_or_default()
}

fn push(
    out: &mut Vec<Chunk>,
    lines: &[&str],
    start_line: usize,
    end_line: usize,
    kind: &str,
    name: &str,
    context: Option<&str>,
) {
    let body = slice(lines, start_line, end_line).join("\n");
    if body.trim().is_empty() {
        return;
    }
    let text = match context {
        Some(line) => format!("{line}\n{body}"),
        None => body,
    };
    out.push(Chunk {
        span: Span {
            start_line,
            end_line,
            kind: kind.to_owned(),
            name: name.to_owned(),
        },
        text: cut(text),
    });
}

fn slice<'a, 'b>(lines: &'b [&'a str], start_line: usize, end_line: usize) -> &'b [&'a str] {
    let start = start_line.saturating_sub(1).min(lines.len());
    let end = end_line.min(lines.len()).max(start);
    &lines[start..end]
}

/// `text` cut to `MAX_CHUNK_BYTES` at the last whole line, or at a
/// character when its first line alone is longer.
fn cut(mut text: String) -> String {
    if text.len() <= MAX_CHUNK_BYTES {
        return text;
    }
    let mut end = MAX_CHUNK_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    if let Some(newline) = text[..end].rfind('\n') {
        end = newline;
    }
    text.truncate(end);
    text
}
