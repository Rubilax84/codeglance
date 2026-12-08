//! The counts as text: one line a session, then all of them together, and
//! how much each kind of call answered with.

use super::{Counts, Session};

const PERCENT: usize = 100;
const KB: u64 = 1024;
const MB: u64 = KB * KB;
const TOP_REST: usize = 10;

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
        let name = crate::sessions::short_name(&session.name);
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
    if !all.breakdown.read_by_ext.is_empty() {
        let parts: Vec<String> = all
            .breakdown
            .reads_by_bytes()
            .into_iter()
            .map(|(ext, bucket)| {
                format!(
                    "{ext} {} ({})",
                    counted(bucket.calls, "call"),
                    size(bucket.bytes)
                )
            })
            .collect();
        lines.push(format!("reads: {}", parts.join(", ")));
    }
    if !all.breakdown.other.is_empty() {
        lines.push("Where the rest went:".to_owned());
        for (key, bucket) in all.breakdown.top_other(TOP_REST) {
            lines.push(format!(
                "  {key}  {}, {}",
                counted(bucket.calls, "call"),
                size(bucket.bytes)
            ));
        }
    }
    if all.breakdown.main.transcripts > 0 || all.breakdown.subagent.transcripts > 0 {
        lines.push(format!(
            "turns: main {} ({}), subagent {} ({})",
            counted(all.breakdown.main.turns, "turn"),
            counted(all.breakdown.main.transcripts, "transcript"),
            counted(all.breakdown.subagent.turns, "turn"),
            counted(all.breakdown.subagent.transcripts, "transcript"),
        ));
    }
    let summaries = all.episodes.summaries();
    if !summaries.is_empty() {
        lines.push("Before the first edit:".to_owned());
        for (model, sides) in &summaries {
            for (side, summary) in sides {
                lines.push(format!(
                    "  {model}  {side}  {}  T_pre med {} p90 {}  removable med {}  {}s med  {}",
                    counted(summary.episodes, "episode"),
                    format_median(summary.t_pre_median),
                    summary.t_pre_p90,
                    format_median(summary.t_removable_median),
                    format_median(summary.seconds_median),
                    size(summary.looking_bytes),
                ));
            }
        }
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

fn format_median(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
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

    #[test]
    fn where_the_rest_went_lists_biggest_first_and_caps_at_ten() {
        use super::super::{Breakdown, Bucket};
        let mut breakdown = Breakdown::default();
        for i in 0..12u64 {
            breakdown.other.insert(
                format!("tool_{i:02}"),
                Bucket {
                    calls: 1,
                    bytes: (i + 1) * 100,
                },
            );
        }
        let session = Session {
            name: "5e551on".to_owned(),
            date: "2026-12-01".to_owned(),
            subagents: 0,
            counts: Counts {
                breakdown,
                ..Counts::default()
            },
        };
        let out = report(&[session]);
        let rest: Vec<&str> = out
            .lines()
            .skip_while(|l| *l != "Where the rest went:")
            .skip(1)
            .take_while(|l| l.starts_with("  "))
            .collect();
        assert_eq!(rest.len(), TOP_REST);
        assert_eq!(rest[0], "  tool_11  1 call, 1.2 KB");
        assert_eq!(rest[1], "  tool_10  1 call, 1.1 KB");
        assert_eq!(rest[9], "  tool_02  1 call, 300 B");
        assert!(!out.contains("tool_01"));
        assert!(!out.contains("tool_00"));
    }
}
