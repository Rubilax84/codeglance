//! The counts as one JSON object, for a program to read: every session
//! together, under field names that stay as they are.

use super::{Counts, Session};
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
/// side.
pub fn report(sessions: &[Session]) -> String {
    let mut all = Counts::default();
    for session in sessions {
        all.merge(&session.counts);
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
    })
    .to_string()
}
