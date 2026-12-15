//! The rebuilds of the prompt cache after the cold start, by cause: the
//! cache ran out of time, a compaction replaced the history, or the prefix
//! itself changed, and then why it changed.

use super::changed_cause::ChangedCause;
use std::collections::BTreeMap;

/// How many changed rebuilds a session lists with their response numbers.
pub const LISTED_REBUILDS: usize = 5;

/// One changed rebuild worth investigating: its 1-based response number in
/// the main transcript and its cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangedRebuild {
    pub at: usize,
    pub cause: ChangedCause,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Rebuilds {
    pub expired: usize,
    pub compacted: usize,
    pub changed: usize,
    /// The changed ones by cause, subagents' included: adds up to `changed`.
    pub changed_by_cause: BTreeMap<ChangedCause, usize>,
    /// The first changed rebuilds of the main transcript.
    pub changed_at: Vec<ChangedRebuild>,
}

impl Rebuilds {
    pub fn total(&self) -> usize {
        self.expired + self.compacted + self.changed
    }

    /// Counts a changed rebuild; `listed` holds its response number when
    /// it is one of the main transcript's, to list while there is room.
    pub fn add_changed(&mut self, cause: ChangedCause, listed: Option<usize>) {
        self.changed += 1;
        *self.changed_by_cause.entry(cause).or_default() += 1;
        if let Some(at) = listed
            && self.changed_at.len() < LISTED_REBUILDS
        {
            self.changed_at.push(ChangedRebuild { at, cause });
        }
    }

    pub fn merge(&mut self, other: &Rebuilds) {
        self.expired = self.expired.saturating_add(other.expired);
        self.compacted = self.compacted.saturating_add(other.compacted);
        self.changed = self.changed.saturating_add(other.changed);
        for (cause, count) in &other.changed_by_cause {
            let own = self.changed_by_cause.entry(*cause).or_default();
            *own = own.saturating_add(*count);
        }
        let room = LISTED_REBUILDS.saturating_sub(self.changed_at.len());
        self.changed_at
            .extend(other.changed_at.iter().take(room).copied());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(rebuilds: &Rebuilds) -> Vec<usize> {
        rebuilds
            .changed_at
            .iter()
            .map(|rebuild| rebuild.at)
            .collect()
    }

    #[test]
    fn a_changed_rebuild_is_counted_by_cause_and_listed_while_there_is_room() {
        let mut rebuilds = Rebuilds::default();
        for at in 1..=LISTED_REBUILDS + 1 {
            rebuilds.add_changed(ChangedCause::ToolsLoaded, Some(at));
        }
        rebuilds.add_changed(ChangedCause::Unknown, None);
        assert_eq!(rebuilds.changed, LISTED_REBUILDS + 2);
        assert_eq!(numbers(&rebuilds), [1, 2, 3, 4, 5]);
        assert_eq!(
            rebuilds.changed_by_cause,
            [
                (ChangedCause::ToolsLoaded, LISTED_REBUILDS + 1),
                (ChangedCause::Unknown, 1)
            ]
            .into()
        );
    }

    #[test]
    fn merging_adds_the_causes_and_keeps_at_most_the_listed_number() {
        let mut all = Rebuilds {
            expired: 1,
            ..Rebuilds::default()
        };
        for at in 1..=4 {
            all.add_changed(ChangedCause::ToolsLoaded, Some(at));
        }
        let mut other = Rebuilds {
            compacted: 1,
            ..Rebuilds::default()
        };
        other.add_changed(ChangedCause::ModelSwitch, Some(8));
        other.add_changed(ChangedCause::ToolsLoaded, Some(9));
        all.merge(&other);
        assert_eq!((all.expired, all.compacted, all.changed), (1, 1, 6));
        assert_eq!(all.total(), 8);
        assert_eq!(numbers(&all), [1, 2, 3, 4, 8]);
        assert_eq!(all.changed_at[4].cause, ChangedCause::ModelSwitch);
        assert_eq!(
            all.changed_by_cause,
            [
                (ChangedCause::ModelSwitch, 1),
                (ChangedCause::ToolsLoaded, 5)
            ]
            .into()
        );
    }
}
