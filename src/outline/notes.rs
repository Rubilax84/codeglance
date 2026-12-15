//! The comments that say why: `WHY:`, `NOTE:` and `SAFETY:`. They are read
//! from the comment nodes of the tree the outliner already parsed, never
//! from a second parse, and shown in the outline of a file under the
//! definition they stand in, so the decision is seen before the edit.

use super::nodes::CUT;
use crate::shown::{is_plain, shown};
use serde::{Deserialize, Serialize};
use tree_sitter::{Node, Tree};

/// A longer first line is cut here.
const NOTE_MAX_CHARS: usize = 100;
/// What follows a marker.
const COLON: char = ':';

/// The words that make a comment worth showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Marker {
    #[serde(rename = "WHY")]
    Why,
    #[serde(rename = "NOTE")]
    Note,
    #[serde(rename = "SAFETY")]
    Safety,
}

const MARKERS: &[Marker] = &[Marker::Why, Marker::Note, Marker::Safety];

impl Marker {
    pub fn label(self) -> &'static str {
        match self {
            Marker::Why => "WHY",
            Marker::Note => "NOTE",
            Marker::Safety => "SAFETY",
        }
    }
}

/// One such comment: its marker, its line (1-based) and the rest of its
/// first line, trimmed and cut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub marker: Marker,
    pub line: usize,
    pub text: String,
}

impl Note {
    /// Whether it is on a line of a file of `lines`, with text that shows as
    /// it is and is no longer than a note is cut to: a cache entry nobody
    /// checked could hold anything.
    pub(super) fn is_sound(&self, lines: usize) -> bool {
        (1..=lines).contains(&self.line)
            && is_plain(&self.text)
            && self.text.chars().count() <= NOTE_MAX_CHARS + CUT.chars().count()
    }

    /// Moves a note down by `rows`, as a block of a larger file is.
    pub(super) fn shifted(mut self, rows: usize) -> Note {
        self.line += rows;
        self
    }
}

/// The notes in the comments of `tree`, in the order of their lines.
pub(super) fn read(tree: &Tree, source: &str) -> Vec<Note> {
    let mut notes = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if is_comment(node) {
            notes.extend(in_comment(node, source));
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return notes;
            }
        }
    }
}

/// Every grammar here names its comments `comment`, `line_comment` or
/// `block_comment`.
fn is_comment(node: Node) -> bool {
    node.kind().ends_with("comment") && node.is_named()
}

/// The notes of one comment: of a block, one for each of its lines that
/// starts with a marker after the `*` of a javadoc-style margin.
fn in_comment(node: Node, source: &str) -> Vec<Note> {
    let Ok(text) = node.utf8_text(source.as_bytes()) else {
        return Vec::new();
    };
    let first_row = node.start_position().row;
    text.lines()
        .enumerate()
        .filter_map(|(at, line)| {
            let body = match at {
                0 => after_opener(line),
                _ => line.trim_start().strip_prefix('*').map(margin),
            }?;
            note(body, first_row + at + 1)
        })
        .collect()
}

/// A line of a block after its margin: the stars, then the text.
fn margin(rest: &str) -> &str {
    rest.trim_start_matches('*')
}

/// What follows the opener of a comment: `//`, `///`, `//!`, `#`,
/// `/*`, `/**`. A line that opens none is not a comment's.
fn after_opener(line: &str) -> Option<&str> {
    let line = line.trim_start();
    if let Some(rest) = line.strip_prefix("/*") {
        return Some(rest.trim_start_matches(['*', '!']));
    }
    ["//", "#"].iter().find_map(|opener| {
        line.strip_prefix(opener)
            .map(|rest| rest.trim_start_matches([opener.chars().next().unwrap_or('/'), '!']))
    })
}

/// A note, when `body` starts with a marker and a colon.
fn note(body: &str, line: usize) -> Option<Note> {
    let body = body.trim_start();
    MARKERS.iter().find_map(|&marker| {
        let rest = body.strip_prefix(marker.label())?.strip_prefix(COLON)?;
        Some(Note {
            marker,
            line,
            text: clip(rest),
        })
    })
}

/// The text of a note: without a block's closing `*/`, trimmed, on one
/// line and cut past `NOTE_MAX_CHARS`.
fn clip(rest: &str) -> String {
    let text = rest.trim_end().trim_end_matches("*/").trim();
    match text.char_indices().nth(NOTE_MAX_CHARS) {
        Some((cut, _)) => format!("{}{CUT}", text[..cut].trim_end()),
        None => text.to_owned(),
    }
}

/// `notes` with their text shown as text alone, as the names of symbols are.
pub fn shown_notes(notes: Vec<Note>) -> Vec<Note> {
    notes
        .into_iter()
        .map(|note| Note {
            text: shown(&note.text),
            ..note
        })
        .collect()
}
