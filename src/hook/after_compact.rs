//! `SessionStart` after a compaction: the context is a summary now, and
//! the summary keeps the story but drops the exact command, path and
//! number. This puts back, without waiting to be asked, the transcript
//! entries closest to the work in flight, and says how to find the rest.
//! The summary is the one `keep_summary` kept a moment before: Claude Code
//! writes it to the transcript only after both hooks. The transcript's own
//! last summary stands in when that hook is not set up.

use crate::recall::handoff::SummaryHandoff;
use crate::recall::render::{cut, heading};
use crate::recall::{Recall, session_name, vectors};
use crate::store::PRUNE_AGE;
use crate::transcript::{self, Entry};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

const SOURCE_COMPACT: &str = "compact";
/// The summary's last sections say what was being done and what comes
/// next: what the session needs first.
const QUERY_SECTIONS: usize = 2;
const QUERY_CHARS: usize = 1500;
/// What is put back is read on every later turn, so it stays small: at
/// most `QUERY_SECTIONS` x `HITS_PER_QUERY` entries cut to `SNIPPET_CHARS`,
/// about a thousand tokens.
const HITS_PER_QUERY: usize = 3;
const SNIPPET_CHARS: usize = 600;

pub struct AfterCompact {
    recall: Recall,
}

impl AfterCompact {
    pub fn new(recall: Recall) -> Self {
        AfterCompact { recall }
    }

    /// What to add to the context after a compaction, or `None` for any
    /// other start or a transcript it may not read.
    pub fn context(&self, event: &Value) -> Option<String> {
        if event["source"] != SOURCE_COMPACT {
            return None;
        }
        let path = transcript::allowed(Path::new(event["transcript_path"].as_str()?)).ok()?;
        let jsonl = std::fs::read_to_string(&path).ok()?;
        let entries = transcript::entries(&jsonl);
        let session = session_name(&path);
        let kept =
            SummaryHandoff::at(self.recall.sessions(), &session).and_then(|kept| kept.take());
        let found = match kept.or_else(|| transcript::latest_summary(&jsonl)) {
            Some(summary) => self.closest(&session, &entries, &summary),
            None => Vec::new(),
        };
        vectors::prune(self.recall.sessions(), PRUNE_AGE);
        Some(render(&path, &found))
    }

    fn closest<'a>(&self, session: &str, entries: &'a [Entry], summary: &str) -> Vec<&'a Entry> {
        let mut seen = HashSet::new();
        queries(summary)
            .iter()
            .flat_map(|query| self.recall.rank(session, entries, query, HITS_PER_QUERY))
            .filter(|entry| seen.insert(entry.number))
            .collect()
    }
}

/// The hook's answer on stdout that adds `text` to the context.
pub fn context_output(text: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": text,
        }
    })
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
    let path = path.display();
    let mut text = format!(
        "Nothing from before the compaction is lost: the whole session is in {path}. \
         Before working out again a command, a path, a number or a decision, look it up: \
         `codeglance recall \"<what you need>\" --transcript {path}` lists the entries \
         that match, `codeglance recall --show <number> --transcript {path}` prints one whole."
    );
    if !found.is_empty() {
        let snippets: Vec<String> = found
            .iter()
            .map(|entry| format!("{}\n{}", heading(entry), cut(&entry.text, SNIPPET_CHARS)))
            .collect();
        text.push_str("\n\nThe entries closest to the work in flight:\n\n");
        text.push_str(&snippets.join("\n\n"));
    }
    text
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
