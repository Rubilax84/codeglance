//! The counts as one JSON object, for a program to read: every session
//! together, under field names that stay as they are.

use super::{Session, Totals};
use serde_json::{Value, json};

/// `codeglance_by_tool` is by MCP tool or `cli <subcommand>`;
/// `grep_calls` holds the Grep tool and greps in a shell together, and
/// `grep_in_bash_calls` those in a shell of them. `output_bytes` is the
/// text the calls answered with, by kind: `codeglance`, `grep` (the tool),
/// `grep_in_bash`, `lsp`, `read_whole`, `read_range` and `other`.
/// `other_by_key` breaks `other` down by Bash program group or tool name,
/// `read_by_ext` breaks reads down by extension group, `turns` holds
/// transcript and assistant-turn counts for main and subagent transcripts,
/// and `before_first_edit` summarizes pre-edit lookup episodes per model and
/// side. `cache` is the prompt-cache cost: tokens by how they were billed
/// and `weighted_input_equivalents` (input x1, 5m write x1.25, 1h write x2,
/// read x0.1, output x5; input-token equivalents, not dollars), and the
/// rebuilds after the cold start, in total and by session, by cause
/// (`expired`, `compacted`, `changed`) with the response numbers of the
/// changed ones; each session's `counted_from` is the `MM-DD` its counting
/// began on when `--days` left its earlier entries out, else `null`.
/// `orientation_arms` holds, by arm of the orientation experiment, the
/// subagents drawn into it and their lookups, codeglance calls, read
/// bytes, whole-file reads and turns; `{}` when none was drawn.
///
/// `agent` names each session's agent (`claude`, `codex`), and `by_agent`
/// holds the same totals for each agent with a session, beside them all
/// together. What an agent does not record is `null`, not zero: Codex's
/// `subagents` and `turns.subagent`, and its cache writes and rebuilds.
pub fn report(sessions: &[Session]) -> String {
    let mut report = totals(&Totals::of(sessions));
    report["cache"]["sessions"] = sessions
        .iter()
        .map(|s| {
            let cost = &s.counts.cost;
            let known = !cost.writes_unknown();
            json!({
                "name": s.name,
                "agent": s.agent,
                "counted_from": s.counted_from,
                "weighted_input_equivalents": cost.weighted(),
                "rebuilds": known.then(|| cost.rebuilds()),
                "rebuilds_expired": known.then_some(cost.expired),
                "rebuilds_compacted": known.then_some(cost.compacted),
                "rebuilds_changed": known.then_some(cost.changed),
                "changed_at": known.then_some(&cost.changed_at),
            })
        })
        .collect();
    report["by_agent"] = Totals::by_agent(sessions)
        .iter()
        .map(|(agent, own)| (agent.name().to_owned(), totals(own)))
        .collect();
    report.to_string()
}

/// The fields every set of sessions has, without its list of sessions.
fn totals(totals: &Totals) -> Value {
    let all = &totals.counts;
    let cost = &all.cost;
    let known = !cost.writes_unknown();
    json!({
        "sessions": totals.sessions,
        "subagents": totals.subagents,
        "codeglance_calls": all.codeglance_total(),
        "codeglance_by_tool": all.codeglance,
        "grep_calls": all.greps(),
        "grep_in_bash_calls": all.grep_in_bash,
        "lsp_calls": all.lsp,
        "whole_file_reads": all.read_whole,
        "ranged_reads": all.read_range,
        "output_bytes": all.output,
        "other_by_key": all.breakdown.other,
        "read_by_ext": all.breakdown.read_by_ext,
        "turns": {
            "main": all.breakdown.main,
            "subagent": totals.subagents.map(|_| all.breakdown.subagent),
        },
        "before_first_edit": all.episodes.summaries(),
        "orientation_arms": totals.arms.json(),
        "cache": {
            "responses": cost.responses,
            "input_tokens": cost.input,
            "cache_write_5m_tokens": known.then_some(cost.write_5m),
            "cache_write_1h_tokens": known.then_some(cost.write_1h),
            "cache_read_tokens": cost.read,
            "output_tokens": cost.output,
            "weighted_input_equivalents": cost.weighted(),
            "rebuilds": known.then(|| cost.rebuilds()),
            "rebuilds_expired": known.then_some(cost.expired),
            "rebuilds_compacted": known.then_some(cost.compacted),
            "rebuilds_changed": known.then_some(cost.changed),
        },
    })
}
