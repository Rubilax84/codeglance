//! The pieces of a source file that are embedded, cut by lines along its
//! outline: one per top-level declaration, a class split into its header
//! and one chunk per method.

use crate::outline::{BINARY, LARGE, Outline, Symbol};
use serde::{Deserialize, Serialize};

/// Raised whenever how a file is cut changes: it is part of every vector's key.
pub const CHUNKER_VERSION: u32 = 1;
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
/// without symbols is one chunk; binary and oversized files have none.
pub fn chunks(path: &str, outline: &Outline, source: &str) -> Vec<Chunk> {
    if outline.parsed_as == BINARY || outline.parsed_as == LARGE {
        return Vec::new();
    }
    let lines: Vec<&str> = source.lines().collect();
    let mut out = Vec::new();
    if outline.symbols.is_empty() {
        let name = path.rsplit('/').next().unwrap_or(path);
        push(&mut out, &lines, 1, lines.len(), FILE_KIND, name, None);
    }
    for symbol in &outline.symbols {
        let kind = symbol.kind.label();
        let Some(first) = symbol.children.first() else {
            let (start, end) = (symbol.start_line, symbol.end_line);
            push(&mut out, &lines, start, end, kind, &symbol.name, None);
            continue;
        };
        let header_end = first.start_line.saturating_sub(1).max(symbol.start_line);
        let (start, name) = (symbol.start_line, &symbol.name);
        push(&mut out, &lines, start, header_end, kind, name, None);
        let context = name_line(&lines, symbol, header_end);
        for child in &symbol.children {
            let name = format!("{}.{}", symbol.name, child.name);
            let (start, end, kind) = (child.start_line, child.end_line, child.kind.label());
            push(&mut out, &lines, start, end, kind, &name, Some(context));
        }
    }
    out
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
