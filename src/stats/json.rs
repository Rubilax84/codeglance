//! The counts as one JSON object, for a program to read: every session
//! together, under field names that stay as they are.

use super::{Arms, Counts, Session};
use serde_json::json;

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
pub fn report(sessions: &[Session]) -> String {
    let mut all = Counts::default();
    let mut arms = Arms::default();
    for session in sessions {
        all.merge(&session.counts);
        arms.merge(&session.arms);
    }
    json!({
        "sessions": sessions.len(),
        "subagents": sessions.iter().map(|s| s.subagents).sum::<usize>(),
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
            "subagent": all.breakdown.subagent,
        },
        "before_first_edit": all.episodes.summaries(),
        "orientation_arms": arms.json(),
        "cache": {
            "responses": all.cost.responses,
            "input_tokens": all.cost.input,
            "cache_write_5m_tokens": all.cost.write_5m,
            "cache_write_1h_tokens": all.cost.write_1h,
            "cache_read_tokens": all.cost.read,
            "output_tokens": all.cost.output,
            "weighted_input_equivalents": all.cost.weighted(),
            "rebuilds": all.cost.rebuilds(),
            "rebuilds_expired": all.cost.expired,
            "rebuilds_compacted": all.cost.compacted,
            "rebuilds_changed": all.cost.changed,
            "sessions": sessions.iter().map(|s| json!({
                "name": s.name,
                "counted_from": s.counted_from,
                "weighted_input_equivalents": s.counts.cost.weighted(),
                "rebuilds": s.counts.cost.rebuilds(),
                "rebuilds_expired": s.counts.cost.expired,
                "rebuilds_compacted": s.counts.cost.compacted,
                "rebuilds_changed": s.counts.cost.changed,
                "changed_at": s.counts.cost.changed_at,
            })).collect::<Vec<_>>(),
        },
    })
    .to_string()
}
