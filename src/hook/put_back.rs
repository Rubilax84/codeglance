//! The first prompt or tool call after a compaction: the context is a
//! summary now, and the summary keeps the story but drops the exact
//! command, path and number. This puts back, without waiting to be asked,
//! the transcript entries closest to the work in flight. It asks about the
//! summary `keep_summary` kept: Claude Code hands it to `PostCompact`
//! only, after the `SessionStart` hook has run, so this is the first hook
//! that can read it. Taking it makes this happen once per compaction.

use crate::recall::handoff::SummaryHandoff;
use crate::recall::render::{cut, heading};
use crate::recall::{Recall, session_name};
use crate::transcript::{self, Entry};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Set on the event of a subagent's tool call: its context is its own, not
/// the one that was compacted.
const AGENT_ID: &str = "agent_id";
/// The summary's last sections say what was being done and what comes
/// next: what the session needs first.
const QUERY_SECTIONS: usize = 2;
const QUERY_CHARS: usize = 1500;
/// What is put back is read on every later turn, so it stays small: at
/// most `QUERY_SECTIONS` x `HITS_PER_QUERY` entries cut to `SNIPPET_CHARS`,
/// about a thousand tokens.
const HITS_PER_QUERY: usize = 3;
const SNIPPET_CHARS: usize = 600;

/// A compaction's summary not yet asked about, and the transcript it is
/// asked of.
pub struct PutBack {
    path: PathBuf,
    summary: String,
}

impl PutBack {
    /// Takes the summary kept for the session of `event`: `None`, at the
    /// cost of a file lookup, on every prompt and tool call but the first
    /// after a compaction, for a subagent's call and for a transcript it
    /// may not read.
    pub fn due(event: &Value, sessions: &Path) -> Option<PutBack> {
        if event[AGENT_ID].is_string() {
            return None;
        }
        let path = transcript::allowed(Path::new(event["transcript_path"].as_str()?)).ok()?;
        let summary = SummaryHandoff::at(sessions, &session_name(&path))?.take()?;
        Some(PutBack { path, summary })
    }

    /// The entries to add to the context, or `None` when none matches.
    pub fn context(&self, recall: &Recall) -> Option<String> {
        let entries = transcript::entries(&std::fs::read_to_string(&self.path).ok()?);
        let session = session_name(&self.path);
        let mut seen = HashSet::new();
        let found: Vec<&Entry> = queries(&self.summary)
            .iter()
            .flat_map(|query| recall.rank(&session, &entries, query, HITS_PER_QUERY))
            .filter(|entry| seen.insert(entry.number))
            .collect();
        (!found.is_empty()).then(|| render(&self.path, &found))
    }
}

/// The last sections of the summary, each cut short; without headings,
/// its end. A heading is a line that starts with `#` or `N.`, unindented:
/// an indented `3.` is an item of the section above it.
fn queries(summary: &str) -> Vec<String> {
    let mut sections: Vec<String> = vec![String::new()];
    for line in summary.lines() {
        if is_heading(line) {
            sections.push(String::new());
        }
        let section = sections.last_mut().expect("never empty");
        section.push_str(line);
        section.push('\n');
    }
    sections.retain(|section| !section.trim().is_empty());
    let last = sections.len().saturating_sub(QUERY_SECTIONS);
    sections[last..]
        .iter()
        .map(|section| section.chars().take(QUERY_CHARS).collect())
        .collect()
}

fn is_heading(line: &str) -> bool {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    line.starts_with('#') || (digits > 0 && line[digits..].starts_with(". "))
}

fn render(path: &Path, found: &[&Entry]) -> String {
    let snippets: Vec<String> = found
        .iter()
        .map(|entry| format!("{}\n{}", heading(entry), cut(&entry.text, SNIPPET_CHARS)))
        .collect();
    format!(
        "The entries from before the compaction closest to the work in flight; \
         `codeglance recall --show <number> --transcript {}` prints one whole.\n\n{}",
        path.display(),
        snippets.join("\n\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_is_a_hash_or_a_number_and_a_dot() {
        for heading in [
            "# Work",
            "## Next",
            "8. Current Work:",
            "12. Next step",
            "1. a",
        ] {
            assert!(is_heading(heading), "{heading}");
        }
        for line in [
            "  12. Next step",
            "     3. an item of the section above",
            " # indented",
            "8.5 percent",
            "Work:",
            "- 1. item",
            "1.",
            "12 apples",
            ". dot",
            "",
        ] {
            assert!(!is_heading(line), "{line}");
        }
    }

    #[test]
    fn the_questions_are_the_last_sections_cut_short() {
        let summary = "intro\n1. Request:\n ask\n2. Work:\n doing\n3. Next:\n then";
        assert_eq!(
            queries(summary),
            ["2. Work:\n doing\n", "3. Next:\n then\n"]
        );
        assert_eq!(queries("no headings at all"), ["no headings at all\n"]);
        assert_eq!(queries("1. Only:\n one"), ["1. Only:\n one\n"]);
        let nested = "8. Current Work:\n   1. built it\n   2. checked it\n9. Next Step:\n   ship";
        assert_eq!(
            queries(nested),
            [
                "8. Current Work:\n   1. built it\n   2. checked it\n",
                "9. Next Step:\n   ship\n"
            ],
            "an item is part of its section"
        );
        assert!(queries("").is_empty());
        let long = format!("1. A:\n{}", "é".repeat(QUERY_CHARS * 2));
        assert_eq!(queries(&long)[0].chars().count(), QUERY_CHARS);
    }
}
