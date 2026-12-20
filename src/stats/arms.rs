//! The orientation experiment compared (#6): each subagent's counts added
//! to the arm it was drawn into at its start (`sessions::arm`), found in
//! its folder of the sessions' folder. A subagent with no arm kept (one
//! before the experiment, or started with it off) counts in no arm. Per
//! arm: how many subagents, the codeglance share of their lookups, the
//! bytes their reads answered with (Read and Bash reads), the files read
//! whole and their turns, in all and per subagent: the arms are 70 and 30
//! in a hundred, so only the means compare.

use super::Counts;
use crate::sessions::arm::Arm;
use crate::sessions::session_name;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// What a subagent's transcript is named after its id.
const AGENT_PREFIX: &str = "agent-";
const PERCENT: usize = 100;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ArmTotals {
    pub subagents: usize,
    pub counts: Counts,
}

impl ArmTotals {
    /// The bytes the reads answered with, whole and by range.
    pub fn read_bytes(&self) -> u64 {
        ["read_whole", "read_range"]
            .iter()
            .filter_map(|kind| self.counts.output.get(kind))
            .sum()
    }

    /// The part of the lookups made through codeglance, in percent.
    pub fn codeglance_percent(&self) -> Option<usize> {
        let lookups = self.counts.lookups();
        (lookups > 0).then(|| self.counts.codeglance_total() * PERCENT / lookups)
    }

    pub fn turns(&self) -> usize {
        self.counts.breakdown.subagent.turns
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Arms(BTreeMap<Arm, ArmTotals>);

impl Arms {
    /// The arm the subagent of `transcript`, of the session of `main`,
    /// was drawn into, kept in `sessions`.
    pub fn arm_of(sessions: &Path, main: &Path, transcript: &Path) -> Option<Arm> {
        let stem = session_name(transcript);
        let agent = stem.strip_prefix(AGENT_PREFIX)?;
        Arm::recorded(sessions, &session_name(main), agent)
    }

    /// Adds one subagent's `counts` to `arm`.
    pub fn add(&mut self, arm: Arm, counts: &Counts) {
        let totals = self.0.entry(arm).or_default();
        totals.subagents += 1;
        totals.counts.merge(counts);
    }

    pub fn merge(&mut self, other: &Arms) {
        for (arm, totals) in &other.0 {
            let mine = self.0.entry(*arm).or_default();
            mine.subagents += totals.subagents;
            mine.counts.merge(&totals.counts);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// One line an arm, under a line saying what they are.
    pub fn lines(&self, size: impl Fn(u64) -> String) -> Vec<String> {
        let mut lines = vec!["Orientation experiment, subagents by arm:".to_owned()];
        for (arm, totals) in &self.0 {
            let n = totals.subagents.max(1);
            let share = totals
                .codeglance_percent()
                .map_or("no lookups".to_owned(), |percent| {
                    format!(
                        "codeglance {percent}% of {} lookups",
                        totals.counts.lookups()
                    )
                });
            lines.push(format!(
                "  {}  subagents {}  {share}  read {} ({} a subagent), {} whole  turns {} ({} a subagent)",
                arm.name(),
                totals.subagents,
                size(totals.read_bytes()),
                size(totals.read_bytes() / n as u64),
                totals.counts.read_whole,
                totals.turns(),
                totals.turns() / n,
            ));
        }
        lines
    }

    /// One compact line per arm scope with labeled counts and units.
    pub fn lines_compact(&self, size: impl Fn(u64) -> String) -> Vec<String> {
        self.0
            .iter()
            .map(|(arm, totals)| {
                let n = totals.subagents.max(1);
                let share = totals
                    .codeglance_percent()
                    .map_or("no-lkp".to_owned(), |p| {
                        format!("cg={p}%/{}lkp", totals.counts.lookups())
                    });
                format!(
                    "arm {}: sub={} {share} rd={}/{}/sub rw={} turns={}/{}/sub",
                    arm.name(),
                    totals.subagents,
                    size(totals.read_bytes()),
                    size(totals.read_bytes() / n as u64),
                    totals.counts.read_whole,
                    totals.turns(),
                    totals.turns() / n,
                )
            })
            .collect()
    }

    /// Each arm by name, with the same numbers as `lines`.
    pub fn json(&self) -> Value {
        let arms: serde_json::Map<String, Value> = self
            .0
            .iter()
            .map(|(arm, totals)| {
                let value = json!({
                    "subagents": totals.subagents,
                    "lookups": totals.counts.lookups(),
                    "codeglance_calls": totals.counts.codeglance_total(),
                    "read_bytes": totals.read_bytes(),
                    "whole_file_reads": totals.counts.read_whole,
                    "turns": totals.turns(),
                });
                (arm.name().to_owned(), value)
            })
            .collect();
        Value::Object(arms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subagent(codeglance: usize, grep: usize, read: u64, whole: usize, turns: usize) -> Counts {
        let mut counts = Counts {
            grep,
            read_whole: whole,
            ..Counts::default()
        };
        if codeglance > 0 {
            counts.codeglance.insert("read_symbol".into(), codeglance);
        }
        counts.add_output("read_whole", read);
        counts.add_output("read_range", read);
        counts.add_output("grep", 1_000);
        counts.breakdown.record_transcript(true, turns);
        counts
    }

    #[test]
    fn each_arm_adds_its_subagents_and_lines_say_totals_and_means() {
        let mut arms = Arms::default();
        arms.add(Arm::Orientation, &subagent(3, 1, 100, 1, 10));
        arms.add(Arm::Orientation, &subagent(1, 3, 300, 0, 20));
        let mut other = Arms::default();
        other.add(Arm::None, &subagent(0, 0, 50, 2, 5));
        arms.merge(&other);
        let lines = arms.lines(|bytes| format!("{bytes} B"));
        assert_eq!(
            lines,
            [
                "Orientation experiment, subagents by arm:",
                "  orientation  subagents 2  codeglance 50% of 8 lookups  read 800 B (400 B a subagent), 1 whole  turns 30 (15 a subagent)",
                "  none  subagents 1  no lookups  read 100 B (100 B a subagent), 2 whole  turns 5 (5 a subagent)",
            ]
        );
        let json = arms.json();
        assert_eq!(json["orientation"]["read_bytes"], 800);
        assert_eq!(json["orientation"]["codeglance_calls"], 4);
        assert_eq!(json["none"]["whole_file_reads"], 2);
        assert_eq!(json["none"]["turns"], 5);
        assert!(!arms.is_empty() && Arms::default().is_empty());
    }

    #[test]
    fn a_subagent_s_arm_is_found_by_its_transcript_s_name() {
        let sessions = tempfile::tempdir().unwrap();
        Arm::None.record(sessions.path(), "s1", "a77");
        let main = Path::new("/p/s1.jsonl");
        let found = |file: &str| Arms::arm_of(sessions.path(), main, Path::new(file));
        assert_eq!(found("/p/s1/subagents/agent-a77.jsonl"), Some(Arm::None));
        assert_eq!(found("/p/s1/subagents/agent-a78.jsonl"), None);
        assert_eq!(
            found("/p/s1/subagents/a77.jsonl"),
            None,
            "not a subagent's name"
        );
    }
}
