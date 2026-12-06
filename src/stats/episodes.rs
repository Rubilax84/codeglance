//! Pre-edit lookup episodes: from a real user prompt to the first edit tool
//! call, how many assistant turns spent only looking around (`T_pre`), how
//! many of those turns a single context pack around the first edited file
//! could have replaced (`T_removable`), how long that took, and how many
//! answer bytes it read.
//!
//! Only numeric aggregates and model/side labels leave this module; file
//! paths and transcript text are discarded as soon as each episode closes.

use super::Call;
use super::reads::{has_user_text, is_lookup, matches_edited_or_test, read_paths};
use crate::neighbours::{edited_path, is_edit_tool, utc};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

const UNKNOWN_MODEL: &str = "unknown";
const MAIN_SIDE: &str = "main";
const SUBAGENT_SIDE: &str = "subagent";

/// Counts of one completed prompt-to-first-edit episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Episode {
    pub t_pre: usize,
    pub t_removable: usize,
    pub looking_bytes: u64,
    pub seconds: Option<u64>,
}

/// Summary statistics for one `(model, side)` group of episodes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct EpisodeSummary {
    pub episodes: usize,
    pub t_pre_median: f64,
    pub t_pre_p90: usize,
    pub t_removable_median: f64,
    pub seconds_median: f64,
    pub looking_bytes: u64,
}

/// Completed episodes grouped by `(model, is_subagent)`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Episodes {
    groups: BTreeMap<(String, bool), Vec<Episode>>,
}

impl Episodes {
    pub fn record(&mut self, model: String, is_subagent: bool, episode: Episode) {
        self.groups
            .entry((model, is_subagent))
            .or_default()
            .push(episode);
    }

    pub fn merge(&mut self, other: &Episodes) {
        for (key, list) in &other.groups {
            self.groups
                .entry(key.clone())
                .or_default()
                .extend_from_slice(list);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Aggregated summaries keyed by model, then `"main"` / `"subagent"`.
    pub fn summaries(&self) -> BTreeMap<String, BTreeMap<&'static str, EpisodeSummary>> {
        let mut out: BTreeMap<String, BTreeMap<&'static str, EpisodeSummary>> = BTreeMap::new();
        for ((model, is_subagent), list) in &self.groups {
            if list.is_empty() {
                continue;
            }
            let side = if *is_subagent {
                SUBAGENT_SIDE
            } else {
                MAIN_SIDE
            };
            out.entry(model.clone())
                .or_default()
                .insert(side, summarize(list));
        }
        out
    }
}

struct OpenEpisode {
    started_at: Option<u64>,
    model: Option<String>,
    looking_open: bool,
    /// Read paths per looking turn; dropped when the episode closes or resets.
    looking_turns: Vec<Vec<String>>,
    looking_ids: HashSet<String>,
    looking_bytes: u64,
}

/// Per-transcript state machine tracking the currently open episode.
pub(super) struct Tracker {
    is_subagent: bool,
    open: Option<OpenEpisode>,
}

impl Tracker {
    pub(super) fn new(is_subagent: bool) -> Self {
        Tracker {
            is_subagent,
            open: None,
        }
    }

    /// A real user prompt (holding text, not only `tool_result` blocks) starts
    /// a new episode and discards any unfinished previous one.
    pub(super) fn on_user(&mut self, event: &Value) {
        if !has_user_text(&event["message"]["content"]) {
            return;
        }
        self.open = Some(OpenEpisode {
            started_at: event["timestamp"].as_str().and_then(utc::seconds),
            model: None,
            looking_open: true,
            looking_turns: Vec::new(),
            looking_ids: HashSet::new(),
            looking_bytes: 0,
        });
    }

    /// Attributes answer bytes to the open episode when the answered call came
    /// from one of its looking turns.
    pub(super) fn record_answer(&mut self, id: &str, bytes: u64) {
        if let Some(open) = &mut self.open
            && open.looking_ids.remove(id)
        {
            open.looking_bytes += bytes;
        }
    }

    pub(super) fn on_assistant(
        &mut self,
        event: &Value,
        calls: &[(&Value, Call)],
        episodes: &mut Episodes,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        if open.model.is_none()
            && let Some(model) = event["message"]["model"]
                .as_str()
                .filter(|model| !model.is_empty())
        {
            open.model = Some(model.to_owned());
        }
        if calls.is_empty() {
            return;
        }
        if let Some((edit_block, _)) = calls
            .iter()
            .find(|(block, _)| is_edit_tool(block["name"].as_str().unwrap_or_default()))
        {
            let edited = edited_path(
                edit_block["name"].as_str().unwrap_or_default(),
                &edit_block["input"],
            );
            let ended_at = event["timestamp"].as_str().and_then(utc::seconds);
            if let Some(open) = self.open.take() {
                finish(open, edited, ended_at, self.is_subagent, episodes);
            }
            return;
        }
        let all_lookups = calls
            .iter()
            .all(|(block, call)| is_lookup(block["name"].as_str().unwrap_or_default(), call));
        if all_lookups {
            if !open.looking_open {
                return;
            }
            let mut paths = Vec::new();
            for (block, call) in calls {
                let name = block["name"].as_str().unwrap_or_default();
                paths.extend(read_paths(name, &block["input"], call));
                if let Some(id) = block["id"].as_str() {
                    open.looking_ids.insert(id.to_owned());
                }
            }
            open.looking_turns.push(paths);
        } else {
            open.looking_open = false;
        }
    }
}

fn finish(
    open: OpenEpisode,
    edited: Option<&str>,
    ended_at: Option<u64>,
    is_subagent: bool,
    episodes: &mut Episodes,
) {
    let t_pre = open.looking_turns.len();
    let covered = match edited {
        Some(target) => open
            .looking_turns
            .iter()
            .filter(|paths| {
                paths
                    .iter()
                    .any(|path| matches_edited_or_test(path, target))
            })
            .count(),
        None => 0,
    };
    let seconds = match (open.started_at, ended_at) {
        (Some(start), Some(end)) => Some(end.saturating_sub(start)),
        _ => None,
    };
    let model = open.model.unwrap_or_else(|| UNKNOWN_MODEL.to_owned());
    episodes.record(
        model,
        is_subagent,
        Episode {
            t_pre,
            t_removable: covered.saturating_sub(1),
            looking_bytes: open.looking_bytes,
            seconds,
        },
    );
}

fn summarize(episodes: &[Episode]) -> EpisodeSummary {
    let mut t_pre: Vec<usize> = episodes.iter().map(|e| e.t_pre).collect();
    t_pre.sort_unstable();
    let t_pre_u64: Vec<u64> = t_pre.iter().map(|&v| v as u64).collect();

    let mut t_removable: Vec<u64> = episodes.iter().map(|e| e.t_removable as u64).collect();
    t_removable.sort_unstable();

    let mut seconds: Vec<u64> = episodes.iter().filter_map(|e| e.seconds).collect();
    seconds.sort_unstable();

    let looking_bytes: u64 = episodes.iter().map(|e| e.looking_bytes).sum();

    EpisodeSummary {
        episodes: episodes.len(),
        t_pre_median: median(&t_pre_u64),
        t_pre_p90: p90(&t_pre),
        t_removable_median: median(&t_removable),
        seconds_median: median(&seconds),
        looking_bytes,
    }
}

fn median(sorted: &[u64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        sorted[n / 2] as f64
    } else {
        (sorted[n / 2 - 1] as f64 + sorted[n / 2] as f64) / 2.0
    }
}

fn p90(sorted: &[usize]) -> usize {
    let n = sorted.len();
    if n == 0 {
        return 0;
    }
    let rank = (n * 90).div_ceil(100);
    sorted[rank.saturating_sub(1).min(n - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_handles_empty_odd_and_even_counts() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[7]), 7.0);
        assert_eq!(median(&[1, 3, 9]), 3.0);
        assert_eq!(median(&[2, 4]), 3.0);
        assert_eq!(median(&[1, 2, 3, 10]), 2.5);
    }

    #[test]
    fn p90_uses_nearest_rank() {
        assert_eq!(p90(&[]), 0);
        assert_eq!(p90(&[4]), 4);
        assert_eq!(p90(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), 9);
    }
}
