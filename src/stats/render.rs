//! The counts as text: one line a session, then all of them together.

use super::{Counts, Session};

const SHORT_NAME_CHARS: usize = 8;
const PERCENT: usize = 100;

pub fn report(sessions: &[Session]) -> String {
    if sessions.is_empty() {
        return "no session to count".to_owned();
    }
    let subagents: usize = sessions.iter().map(|s| s.subagents).sum();
    let mut lines = vec![format!(
        "{} and {}, newest first:",
        counted(sessions.len(), "session"),
        counted(subagents, "subagent")
    )];
    let mut all = Counts::default();
    for session in sessions {
        all.merge(&session.counts);
        let name: String = session.name.chars().take(SHORT_NAME_CHARS).collect();
        let date = match session.date.as_str() {
            "" => "no calls  ",
            date => date,
        };
        lines.push(format!("  {name}  {date}  {}", line(&session.counts)));
    }
    lines.push(format!("all: {}", line(&all)));
    if !all.codeglance.is_empty() {
        let tools: Vec<String> = all
            .codeglance
            .iter()
            .map(|(tool, count)| format!("{tool} {count}"))
            .collect();
        lines.push(format!("codeglance: {}", tools.join(", ")));
    }
    lines.push(match all.lookups() {
        0 => "no lookups to compare".to_owned(),
        lookups => format!(
            "codeglance took {}% of the {lookups} lookups (codeglance, grep, lsp)",
            all.codeglance_total() * PERCENT / lookups
        ),
    });
    lines.join("\n")
}

/// `codeglance 12  grep 3 (bash 1)  lsp 0  read 4 whole, 9 by range`.
fn line(counts: &Counts) -> String {
    format!(
        "codeglance {}  grep {} (bash {})  lsp {}  read {} whole, {} by range",
        counts.codeglance_total(),
        counts.greps(),
        counts.grep_in_bash,
        counts.lsp,
        counts.read_whole,
        counts.read_range
    )
}

/// `1 session`, `2 sessions`.
fn counted(count: usize, word: &str) -> String {
    match count {
        1 => format!("1 {word}"),
        n => format!("{n} {word}s"),
    }
}
