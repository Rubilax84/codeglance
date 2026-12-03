//! The text a recall answers with: one line per entry found, or entries
//! whole, each headed by its number, time and kind.

use super::Session;
use crate::transcript::Entry;
use std::path::Path;

/// The width of an entry's first line in a list of hits.
const LINE_CHARS: usize = 160;
/// An entry asked for whole is still cut here: one tool result can be
/// megabytes, and the agent reads every character of it.
pub const SHOW_CHARS: usize = 10_000;

pub fn hits(found: &[&Entry], transcript: &Path) -> String {
    if found.is_empty() {
        return "nothing found: try other words (a file name, a command, a number)".to_owned();
    }
    let mut out: Vec<String> = found
        .iter()
        .map(|entry| format!("{}  {}", heading(entry), first_line(&entry.text)))
        .collect();
    out.push(format!(
        "codeglance recall --show <number> --transcript {} prints an entry whole",
        transcript.display()
    ));
    out.join("\n")
}

/// Hits from several sessions: each line starts with the short name of
/// its session, and the sessions' transcripts follow, for `--show`.
pub fn hits_across(found: &[(&Session, &Entry)], searched: usize) -> String {
    if found.is_empty() {
        return format!(
            "nothing found in {searched} of the project's latest sessions: try other words \
             (a file name, a command, a number), or more sessions with --sessions <count>"
        );
    }
    let mut out: Vec<String> = found
        .iter()
        .map(|(session, entry)| {
            format!(
                "{}  {}  {}",
                session.short_name(),
                heading(entry),
                first_line(&entry.text)
            )
        })
        .collect();
    out.push(
        "codeglance recall --show <number> --transcript <its session's transcript> prints an entry whole:"
            .to_owned(),
    );
    let mut listed: Vec<&Path> = Vec::new();
    for (session, _) in found {
        if !listed.contains(&session.path.as_path()) {
            listed.push(&session.path);
            out.push(format!(
                "  {}  {}",
                session.short_name(),
                session.path.display()
            ));
        }
    }
    out.join("\n")
}

pub fn whole(entries: &[&Entry]) -> String {
    entries
        .iter()
        .map(|entry| format!("{}\n{}", heading(entry), cut(&entry.text, SHOW_CHARS)))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// `#12  2026-12-03 09:17  Bash`.
pub fn heading(entry: &Entry) -> String {
    format!("#{}  {}  {}", entry.number, entry.time, entry.kind.label())
}

/// `text` up to `limit` characters, and how many more there were.
pub fn cut(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!(
            "{}… {} more characters",
            &text[..end],
            text[end..].chars().count()
        ),
        None => text.to_owned(),
    }
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    cut(line.trim(), LINE_CHARS)
}
