//! The counts as text: one line a session, then all of them together, and
//! how much each kind of call answered with.

use super::{Counts, Session};

const PERCENT: usize = 100;
const KB: u64 = 1024;
const MB: u64 = KB * KB;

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
        let name = crate::recall::short_name(&session.name);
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
    if !all.output.is_empty() {
        lines.push(format!("answers: {}", answers(&all)));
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

/// How much text each kind of call answered with: the part of the
/// context it took.
fn answers(counts: &Counts) -> String {
    let of = |kind: &str| size(counts.output.get(kind).copied().unwrap_or_default());
    let grep = counts.output.get("grep").copied().unwrap_or_default()
        + counts
            .output
            .get("grep_in_bash")
            .copied()
            .unwrap_or_default();
    format!(
        "codeglance {}  grep {} (bash {})  lsp {}  read {} whole, {} by range  everything else {}",
        of("codeglance"),
        size(grep),
        of("grep_in_bash"),
        of("lsp"),
        of("read_whole"),
        of("read_range"),
        of("other")
    )
}

/// `512 B`, `3.4 KB`, `12.0 MB`.
fn size(bytes: u64) -> String {
    match bytes {
        bytes if bytes < KB => format!("{bytes} B"),
        bytes if bytes < MB => format!("{:.1} KB", bytes as f64 / KB as f64),
        bytes => format!("{:.1} MB", bytes as f64 / MB as f64),
    }
}

/// `1 session`, `2 sessions`.
fn counted(count: usize, word: &str) -> String {
    match count {
        1 => format!("1 {word}"),
        n => format!("{n} {word}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_in_bytes_below_a_kilobyte_then_in_kilobytes_then_in_megabytes() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(KB - 1), "1023 B");
        assert_eq!(size(KB), "1.0 KB");
        assert_eq!(size(MB - KB), "1023.0 KB");
        assert_eq!(size(MB), "1.0 MB");
        assert_eq!(size(MB * 3 / 2), "1.5 MB");
    }

    #[test]
    fn a_report_whose_calls_got_no_answers_has_no_answers_line() {
        let session = Session {
            name: "5e551on".to_owned(),
            date: "2026-12-01".to_owned(),
            subagents: 0,
            counts: Counts {
                grep: 1,
                ..Counts::default()
            },
        };
        assert!(!report(&[session]).contains("answers:"));
    }
}
