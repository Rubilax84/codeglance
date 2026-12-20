//! The short wording of the counts: one line a session and a scope, each
//! count under a label `docs/tools.md` explains.

use super::{KB, MB, PERCENT, TOP_REST, format_median, tokens};
use crate::stats::{Cost, Counts, Session, Totals};

pub fn report(sessions: &[Session]) -> String {
    if sessions.is_empty() {
        return "no sessions".to_owned();
    }
    let totals = Totals::of(sessions);
    let sub = totals
        .subagents
        .map(|n| format!(" {n} sub"))
        .unwrap_or_default();
    let mut lines = vec![format!("{} sess{sub}", sessions.len())];
    lines.extend(sessions.iter().map(session_line));
    let by_agent = Totals::by_agent(sessions);
    if by_agent.len() >= 2 {
        for (agent, own) in by_agent {
            lines.push(format!(
                "{}: {}{}",
                agent.name(),
                line(&own.counts),
                cost_part(&own.counts.cost, false)
            ));
        }
    }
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
            .map(|(tool, count)| format!("{tool}={count}"))
            .collect();
        lines.push(format!("cg-tools: {}", tools.join(" ")));
    }
    if !all.output.is_empty() {
        lines.push(format!("ans: {}", answers(&all)));
    }
    if !all.breakdown.read_by_ext.is_empty() {
        let parts: Vec<String> = all
            .breakdown
            .reads_by_bytes()
            .into_iter()
            .map(|(ext, bucket)| format!("{ext}={}c/{}", bucket.calls, size(bucket.bytes)))
            .collect();
        lines.push(format!("reads: {}", parts.join(" ")));
    }
    if !all.breakdown.other.is_empty() {
        let parts: Vec<String> = all
            .breakdown
            .top_other(TOP_REST)
            .into_iter()
            .map(|(key, bucket)| format!("{key}={}c/{}", bucket.calls, size(bucket.bytes)))
            .collect();
        lines.push(format!("rest: {}", parts.join(" ")));
    }
    if all.breakdown.main.transcripts > 0 || all.breakdown.subagent.transcripts > 0 {
        let subagent = match subagents {
            Some(_) => format!(
                " sub={}t/{}tr",
                all.breakdown.subagent.turns, all.breakdown.subagent.transcripts
            ),
            None => String::new(),
        };
        lines.push(format!(
            "turns: main={}t/{}tr{subagent}",
            all.breakdown.main.turns, all.breakdown.main.transcripts
        ));
    }
    for (model, sides) in &all.episodes.summaries() {
        for (side, summary) in sides {
            lines.push(format!(
                "pre-edit: {model}/{side} ep={} tpre={}/p90={} rem={} {}s {}",
                summary.episodes,
                format_median(summary.t_pre_median),
                summary.t_pre_p90,
                format_median(summary.t_removable_median),
                format_median(summary.seconds_median),
                size(summary.looking_bytes),
            ));
        }
    }
    if !arms.is_empty() {
        lines.extend(arms.lines_compact(size));
    }
    lines.push(match all.lookups() {
        0 => "lookups: 0".to_owned(),
        lookups => format!(
            "cg: {}% of {lookups} lookups",
            all.codeglance_total() * PERCENT / lookups
        ),
    });
    lines.join("\n")
}

fn session_line(session: &Session) -> String {
    let name = crate::sessions::short_name(&session.name);
    let date = if session.date.is_empty() {
        "none"
    } else {
        session.date.as_str()
    };
    let from = session
        .counted_from
        .as_deref()
        .map(|from| format!(" from={from}"))
        .unwrap_or_default();
    format!(
        "{name} {} {date}{from} {}{}",
        session.agent.name(),
        line(&session.counts),
        cost_part(&session.counts.cost, true)
    )
}

fn line(counts: &Counts) -> String {
    let hinted = match counts.hinted_outside {
        0 => String::new(),
        hinted => format!(" hint={hinted}"),
    };
    format!(
        "cg={} grep={}(b={}) lsp={} rw={} rr={}{hinted}",
        counts.codeglance_total(),
        counts.greps(),
        counts.grep_in_bash,
        counts.lsp,
        counts.read_whole,
        counts.read_range
    )
}

fn cost_part(cost: &Cost, with_numbers: bool) -> String {
    if cost.responses == 0 {
        return String::new();
    }
    if cost.writes_unknown() {
        return format!(
            " cost={}tok(in={},rd={},out={})",
            tokens(cost.weighted()),
            tokens(cost.input),
            tokens(cost.read),
            tokens(cost.output)
        );
    }
    format!(
        " cost={}tok(in={},w5={},w1={},rd={},out={}) reb={}{}",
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

fn causes(cost: &Cost, with_numbers: bool) -> String {
    let rebuilds = &cost.rebuilds;
    let mut parts: Vec<String> = [
        ("exp", rebuilds.expired),
        ("cmp", rebuilds.compacted),
        ("chg", rebuilds.changed),
    ]
    .iter()
    .filter(|(_, count)| *count > 0)
    .map(|(name, count)| format!("{name}={count}"))
    .collect();
    let why: Vec<String> = match with_numbers {
        true => rebuilds
            .changed_at
            .iter()
            .map(|rebuild| format!("#{}{}", rebuild.at, rebuild.cause.name()))
            .collect(),
        false => rebuilds
            .changed_by_cause
            .iter()
            .map(|(cause, count)| format!("{}={count}", cause.name()))
            .collect(),
    };
    if let Some(changed) = parts.last_mut().filter(|_| !why.is_empty()) {
        changed.push_str(&format!(":{}", why.join(",")));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("({})", parts.join(","))
    }
}

fn answers(counts: &Counts) -> String {
    let of = |kind: &str| size(counts.output.get(kind).copied().unwrap_or_default());
    let grep = counts.output.get("grep").copied().unwrap_or_default()
        + counts
            .output
            .get("grep_in_bash")
            .copied()
            .unwrap_or_default();
    format!(
        "cg={} grep={}(b={}) lsp={} rw={} rr={} other={}",
        of("codeglance"),
        size(grep),
        of("grep_in_bash"),
        of("lsp"),
        of("read_whole"),
        of("read_range"),
        of("other")
    )
}

fn size(bytes: u64) -> String {
    match bytes {
        bytes if bytes < KB => format!("{bytes}B"),
        bytes if bytes < MB => format!("{:.1}KB", bytes as f64 / KB as f64),
        bytes => format!("{:.1}MB", bytes as f64 / MB as f64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::{ChangedCause, Rebuilds};

    fn cost(rebuilds: Rebuilds, writes_recorded: bool) -> Cost {
        Cost {
            input: 10,
            read: 20,
            output: 30,
            responses: 1,
            rebuilds,
            writes_recorded,
            ..Cost::default()
        }
    }

    #[test]
    fn a_cost_is_left_out_without_responses_and_says_no_writes_it_does_not_know() {
        assert_eq!(cost_part(&Cost::default(), true), "");
        assert_eq!(
            cost_part(&cost(Rebuilds::default(), false), true),
            " cost=162tok(in=10,rd=20,out=30)"
        );
        assert_eq!(
            cost_part(&cost(Rebuilds::default(), true), true),
            " cost=162tok(in=10,w5=0,w1=0,rd=20,out=30) reb=0"
        );
    }

    #[test]
    fn a_rebuild_names_its_cause_by_response_in_a_session_and_by_count_in_a_total() {
        let mut rebuilds = Rebuilds {
            expired: 1,
            compacted: 2,
            ..Rebuilds::default()
        };
        assert_eq!(causes(&cost(rebuilds.clone(), true), true), "(exp=1,cmp=2)");
        rebuilds.add_changed(ChangedCause::ModelSwitch, Some(7));
        rebuilds.add_changed(ChangedCause::ModelSwitch, None);
        let cost = cost(rebuilds, true);
        assert_eq!(causes(&cost, true), "(exp=1,cmp=2,chg=2:#7model_switch)");
        assert_eq!(causes(&cost, false), "(exp=1,cmp=2,chg=2:model_switch=2)");
    }

    #[test]
    fn a_size_changes_its_unit_at_a_kilobyte_and_at_a_megabyte() {
        assert_eq!(size(KB - 1), "1023B");
        assert_eq!(size(KB), "1.0KB");
        assert_eq!(size(MB - KB), "1023.0KB");
        assert_eq!(size(MB), "1.0MB");
    }

    #[test]
    fn a_session_with_nothing_counted_has_no_lines_for_what_is_missing() {
        let session = Session {
            name: "5e551on0".to_owned(),
            date: String::new(),
            agent: crate::stats::Agent::Codex,
            counted_from: None,
            subagents: None,
            counts: Counts::default(),
            arms: Default::default(),
        };
        assert_eq!(
            report(&[session]),
            "1 sess\n\
             5e551on0 codex none cg=0 grep=0(b=0) lsp=0 rw=0 rr=0\n\
             all: cg=0 grep=0(b=0) lsp=0 rw=0 rr=0\n\
             lookups: 0"
        );
    }
}
