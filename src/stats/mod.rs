//! How the agents of a project looked things up: over its latest sessions
//! and their subagents, how many lookups went to codeglance, to grep and
//! to a language server, and how files were read, whole or by range; and
//! how much text each kind of call answered with, the part of the context
//! it took.
//! A shell command that only prints files is a read like the Read tool's.
//! Calls of `codeglance recall` made while developing it are left out.
//! Measured on the work that was done, not on a test run, so a rule added
//! to CLAUDE.md can be judged by the sessions after it. Only the counts
//! are printed, never what a session said.
//! Claude Code's transcripts (`claude`) and Codex's rollouts (`codex`) are
//! each read into the same `Session`, marked by its agent; the report adds
//! them up by agent and all together.

mod agent;
mod arms;
mod call;
mod changed_cause;
mod claude;
mod codex;
mod cost;
mod development;
mod episodes;
mod grep_target;
mod json;
mod ledger;
mod other;
mod reads;
mod rebuild_detector;
mod rebuilds;
mod render;
mod timestamp;
mod totals;
mod window;

pub use agent::Agent;
pub use arms::{ArmTotals, Arms};
pub use call::{Call, classify, read_file};
pub use changed_cause::ChangedCause;
pub use claude::{session, sessions};
pub use codex::sessions as codex_sessions;
pub use cost::Cost;
pub use episodes::{Episode, EpisodeSummary, Episodes};
pub use ledger::SearchFollowups;
pub use other::{Breakdown, Bucket, Turns, read_group};
pub use rebuilds::{ChangedRebuild, Rebuilds};
pub use timestamp::epoch_seconds;
pub use totals::Totals;
pub use window::Window;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    /// By tool or command.
    pub codeglance: BTreeMap<String, usize>,
    pub search_followups: SearchFollowups,
    pub definition_greps: usize,
    pub excluded_greps: usize,
    pub grep: usize,
    pub grep_in_bash: usize,
    pub lsp: usize,
    pub read_whole: usize,
    pub read_range: usize,
    /// Hints given about a repository outside the session's reach (#25).
    pub hinted_outside: usize,
    /// Bytes of text the calls of each [`Call::kind`] answered with.
    pub output: BTreeMap<&'static str, u64>,
    pub breakdown: Breakdown,
    pub episodes: Episodes,
    pub cost: Cost,
}

impl Counts {
    pub fn add(&mut self, call: Call) {
        self.add_input(call, &serde_json::Value::Null)
    }

    fn add_input(&mut self, call: Call, input: &serde_json::Value) {
        if !input.is_null() && matches!(call, Call::Grep | Call::GrepInBash) {
            match call::grep_intent(input, matches!(call, Call::GrepInBash)) {
                call::Intent::Definition => self.definition_greps += 1,
                call::Intent::Other => self.excluded_greps += 1,
                call::Intent::Ambiguous => (),
            }
        }
        match call {
            Call::Codeglance(tool) => *self.codeglance.entry(tool).or_default() += 1,
            Call::Grep => self.grep += 1,
            Call::GrepInBash => self.grep_in_bash += 1,
            Call::Lsp => self.lsp += 1,
            Call::ReadWhole => self.read_whole += 1,
            Call::ReadRange => self.read_range += 1,
            Call::Other(key) => self.breakdown.add_other_call(key),
        }
    }

    pub fn add_output(&mut self, kind: &'static str, bytes: u64) {
        *self.output.entry(kind).or_default() += bytes;
    }

    pub fn merge(&mut self, other: &Counts) {
        for (tool, count) in &other.codeglance {
            *self.codeglance.entry(tool.clone()).or_default() += count;
        }
        self.definition_greps += other.definition_greps;
        self.excluded_greps += other.excluded_greps;
        self.grep += other.grep;
        self.grep_in_bash += other.grep_in_bash;
        self.lsp += other.lsp;
        self.read_whole += other.read_whole;
        self.read_range += other.read_range;
        self.hinted_outside += other.hinted_outside;
        for (kind, bytes) in &other.output {
            self.add_output(kind, *bytes);
        }
        self.search_followups.merge(&other.search_followups);
        self.breakdown.merge(&other.breakdown);
        self.episodes.merge(&other.episodes);
        self.cost.merge(&other.cost);
    }

    pub fn codeglance_total(&self) -> usize {
        self.codeglance.values().sum()
    }

    pub fn greps(&self) -> usize {
        self.grep + self.grep_in_bash
    }

    /// Every lookup: codeglance, grep and the language server.
    pub fn lookups(&self) -> usize {
        self.codeglance_total() + self.greps() + self.lsp
    }
}

/// One session with its subagents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub name: String,
    pub agent: Agent,
    /// `YYYY-MM-DD` of its last call counted, empty when it made none.
    pub date: String,
    /// `MM-DD` of its first entry counted, when the window left earlier
    /// ones out.
    pub counted_from: Option<String>,
    /// `None` when its agent keeps no subagents apart.
    pub subagents: Option<usize>,
    pub counts: Counts,
    /// Its subagents' counts by the orientation arm each was drawn into.
    pub arms: Arms,
}

/// The counts of Claude Code's transcripts at `paths` in `window`, newest
/// first as given, and all of them; with `kept`, the sessions' folders,
/// their subagents by arm too.
pub fn report(paths: &[PathBuf], window: Window, kept: Option<&Path>) -> String {
    render::report(&sessions(paths, window, kept))
}

/// The counts of Claude Code's transcripts at `paths` in `window` all
/// together, as one JSON object.
pub fn report_json(paths: &[PathBuf], window: Window, kept: Option<&Path>) -> String {
    json::report(&sessions(paths, window, kept))
}

/// The counts of `sessions`, of any agent, one line each in their order,
/// then by agent and all together.
pub fn report_of(sessions: &[Session]) -> String {
    render::report(sessions)
}

/// Compact variant of [`report_of`]: one line per session and scope with
/// concise labeled counts and units.
pub fn report_compact_of(sessions: &[Session]) -> String {
    render::compact::report(sessions)
}

/// The counts of `sessions`, of any agent, as one JSON object.
pub fn report_json_of(sessions: &[Session]) -> String {
    json::report(sessions)
}

/// `first` and `second`, each newest first by the date of its latest call,
/// as one list newest first; each keeps its own order among equal dates,
/// and `first`'s go before `second`'s of the same date.
pub fn newest_first(first: Vec<Session>, second: Vec<Session>) -> Vec<Session> {
    let mut merged = Vec::with_capacity(first.len() + second.len());
    let mut first = first.into_iter().peekable();
    let mut second = second.into_iter().peekable();
    while let (Some(a), Some(b)) = (first.peek(), second.peek()) {
        let next = match b.date > a.date {
            true => second.next(),
            false => first.next(),
        };
        merged.extend(next);
    }
    merged.extend(first);
    merged.extend(second);
    merged
}

/// Counts only. A bare identifier may ask for every match, so keep it separate.
pub fn adoption(sessions: &[Session]) -> serde_json::Value {
    let counts = Totals::of(sessions).counts;
    let mut groups = BTreeMap::<&str, usize>::new();
    for (tool, n) in &counts.codeglance {
        let key = group(tool);
        *groups.entry(key).or_default() += n;
    }
    let definitions = groups.get("definitions").copied().unwrap_or(0);
    let total = counts.greps().saturating_sub(counts.excluded_greps);
    let unknown = total.saturating_sub(counts.definition_greps);
    serde_json::json!({
        "codeglance": groups,
        "search_followups": counts.search_followups,
        "excluded_greps": counts.excluded_greps,
        "definition_greps": counts.definition_greps,
        "ambiguous_greps": unknown,
        "ambiguous_fraction": (total > 0).then(|| unknown as f64 / total as f64),
        "definition_share": (total > 0 && unknown * 10 <= total * 3)
            .then(|| definitions as f64 / (definitions + counts.definition_greps) as f64),
    })
}

fn group(tool: &str) -> &'static str {
    match tool.strip_prefix("cli ").unwrap_or(tool) {
        "find" | "find_symbol" => "definitions",
        "read" | "read_symbol" => "implementations",
        "uses" | "find_uses" => "uses",
        "file" | "map_file" | "map" | "map_project" | "projects" | "list_projects" => "outlines",
        "search" | "search_code" => "semantic",
        "review" | "review_diff" | "similar" | "dead" | "dead_code" => "analysis",
        "board" | "claim" | "release" | "note" => "coordination",
        "?" => "unknown",
        "serve" | "context" | "instructions" | "doctor" | "hook" | "agy-allow" | "model"
        | "grammar" | "index" | "eval" | "stats" | "skill" | "recall" => "maintenance",
        _ => "other",
    }
}

#[test]
fn every_navigation_and_management_command_has_a_group() {
    use clap::CommandFactory;
    for command in crate::args::Cli::command().get_subcommands() {
        assert_ne!(group(command.get_name()), "other", "{}", command.get_name());
    }
    for name in crate::server::read_only_tools()
        .into_iter()
        .chain(crate::server::board_tools())
    {
        assert_ne!(group(&name), "other", "{name}");
    }
}
