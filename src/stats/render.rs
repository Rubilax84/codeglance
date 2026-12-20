//! The counts as text: one line a session, then all of them together, and
//! how much each kind of call answered with.

use super::{Cost, Counts, Session, Totals};

pub mod compact;

const PERCENT: usize = 100;
const KB: u64 = 1024;
const MB: u64 = KB * KB;
const TOP_REST: usize = 10;
/// The width of the agent's name in a session's line: the longest name's.
const AGENT_WIDTH: usize = 6;

pub fn report(sessions: &[Session]) -> String {
    if sessions.is_empty() {
        return "no session to count".to_owned();
    }
    let totals = Totals::of(sessions);
    let mut lines = vec![header(sessions.len(), totals.subagents)];
    lines.extend(sessions.iter().map(session_line));
    lines.extend(agent_lines(sessions));
    let Totals {
        counts: all,
        arms,
        subagents,
        ..
    } = totals;
    lines.push(format!(
        "all: {}{}",
        line(&all),
        cost_part(&all.cost, false)
    ));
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
        let subagent = match subagents {
            Some(_) => format!(
                ", subagent {} ({})",
                counted(all.breakdown.subagent.turns, "turn"),
                counted(all.breakdown.subagent.transcripts, "transcript"),
            ),
            None => String::new(),
        };
        lines.push(format!(
            "turns: main {} ({}){subagent}",
            counted(all.breakdown.main.turns, "turn"),
            counted(all.breakdown.main.transcripts, "transcript"),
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
    if !arms.is_empty() {
        lines.extend(arms.lines(size));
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
/// The first line: how many sessions, and their subagents when the agent records them.
fn header(sessions: usize, subagents: Option<usize>) -> String {
    format!(
        "{}{}, newest first:",
        counted(sessions, "session"),
        subagents
            .map(|subagents| format!(" and {}", counted(subagents, "subagent")))
            .unwrap_or_default()
    )
}

fn session_line(session: &Session) -> String {
    let name = crate::sessions::short_name(&session.name);
    let date = match session.date.as_str() {
        "" => "no calls  ",
        date => date,
    };
    let from = match &session.counted_from {
        Some(from) => format!(" (counted from {from})"),
        None => String::new(),
    };
    format!(
        "  {name}  {:<AGENT_WIDTH$}  {date}{from}  {}{}",
        session.agent.name(),
        line(&session.counts),
        cost_part(&session.counts.cost, true)
    )
}

/// One line per agent, only when the sessions come from more than one.
fn agent_lines(sessions: &[Session]) -> Vec<String> {
    let by_agent = Totals::by_agent(sessions);
    if by_agent.len() < 2 {
        return Vec::new();
    }
    by_agent
        .iter()
        .map(|(agent, own)| {
            format!(
                "{}: {}{}",
                agent.name(),
                line(&own.counts),
                cost_part(&own.counts.cost, false)
            )
        })
        .collect()
}

fn line(counts: &Counts) -> String {
    let hinted = match counts.hinted_outside {
        0 => String::new(),
        hinted => format!("  hinted outside reach {hinted}"),
    };
    format!(
        "codeglance {}  grep {} (bash {})  lsp {}  read {} whole, {} by range{hinted}",
        counts.codeglance_total(),
        counts.greps(),
        counts.grep_in_bash,
        counts.lsp,
        counts.read_whole,
        counts.read_range
    )
}

/// `  cost 1.2M (in 10, write 5m 20.0k, 1h 3, read 4.0M, out 12.0k)  rebuilds 108
/// (expired 90, compacted 10, changed 8: #14, #40)`: input-token equivalents,
/// nothing when no response carried usage. The response numbers are of one
/// transcript, so a total leaves them out. Without writes recorded, only
/// `  cost 1.2M (in 10, read 4.0M, out 12.0k)`.
fn cost_part(cost: &Cost, with_numbers: bool) -> String {
    if cost.responses == 0 {
        return String::new();
    }
    if cost.writes_unknown() {
        return format!(
            "  cost {} (in {}, read {}, out {})",
            tokens(cost.weighted()),
            tokens(cost.input),
            tokens(cost.read),
            tokens(cost.output)
        );
    }
    format!(
        "  cost {} (in {}, write 5m {}, 1h {}, read {}, out {})  rebuilds {}{}",
        tokens(cost.weighted()),
        tokens(cost.input),
        tokens(cost.write_5m),
        tokens(cost.write_1h),
        tokens(cost.read),
        tokens(cost.output),
        cost.rebuilds.total(),
        causes(cost, with_numbers)
    )
}

/// ` (expired 9, compacted 1, changed 2: #14 tools_loaded, #40 unknown)`
/// for a session, its listed rebuilds by number; for a total
/// ` (expired 9, changed 3: tools_loaded 2, unknown 1)`. A zero count is
/// left out.
fn causes(cost: &Cost, with_numbers: bool) -> String {
    let rebuilds = &cost.rebuilds;
    let mut parts: Vec<String> = [
        ("expired", rebuilds.expired),
        ("compacted", rebuilds.compacted),
        ("changed", rebuilds.changed),
    ]
    .iter()
    .filter(|(_, count)| *count > 0)
    .map(|(name, count)| format!("{name} {count}"))
    .collect();
    let why: Vec<String> = match with_numbers {
        true => rebuilds
            .changed_at
            .iter()
            .map(|rebuild| format!("#{} {}", rebuild.at, rebuild.cause.name()))
            .collect(),
        false => rebuilds
            .changed_by_cause
            .iter()
            .map(|(cause, count)| format!("{} {count}", cause.name()))
            .collect(),
    };
    if let Some(changed) = parts.last_mut().filter(|_| !why.is_empty()) {
        changed.push_str(&format!(": {}", why.join(", ")));
    }
    match parts.is_empty() {
        true => String::new(),
        false => format!(" ({})", parts.join(", ")),
    }
}

/// `850`, `12.3k`, `4.1M`.
fn tokens(count: u64) -> String {
    match count {
        count if count < 1_000 => count.to_string(),
        count if count < 1_000_000 => format!("{:.1}k", count as f64 / 1_000.0),
        count => format!("{:.1}M", count as f64 / 1_000_000.0),
    }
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
            agent: super::super::Agent::Claude,
            counted_from: None,
            subagents: Some(0),
            arms: super::super::Arms::default(),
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
            agent: super::super::Agent::Claude,
            counted_from: None,
            subagents: Some(0),
            arms: super::super::Arms::default(),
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
