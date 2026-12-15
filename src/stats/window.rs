//! Which entries of a transcript are counted: all of them (`--sessions`),
//! or only those written since a time (`--days`), so a session resumed
//! inside the window brings in what it did there and not its history.

use super::timestamp;
use serde_json::Value;

/// `MM-DD` of a timestamp, after its `YYYY-`.
const MONTH_DAY: std::ops::Range<usize> = 5..10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// Every entry of every transcript.
    Whole,
    /// The entries at or after this second since 1970.
    Since(i64),
}

impl Window {
    /// Whether the file `entry` may hold an entry in the window: one last
    /// written before it holds none, so it is not opened. One whose time
    /// cannot be read is opened.
    pub(super) fn may_hold(self, entry: &std::fs::DirEntry) -> bool {
        let Window::Since(since) = self else {
            return true;
        };
        let written = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
        written.is_none_or(|at| i64::try_from(at.as_secs()).unwrap_or(i64::MAX) >= since)
    }
}

/// Walks one transcript's entries in order and says which are counted.
pub(super) struct Cut {
    since: Option<i64>,
    /// Whether the latest entry with a readable time was in the window; an
    /// entry without one goes with it.
    inside: bool,
    /// An entry before the window was passed over.
    skipped: bool,
    /// `MM-DD` of the first entry counted, when one before the window came
    /// before it.
    counted_from: Option<String>,
    counted: bool,
}

impl Cut {
    pub(super) fn new(window: Window) -> Self {
        let since = match window {
            Window::Whole => None,
            Window::Since(since) => Some(since),
        };
        Cut {
            since,
            inside: since.is_none(),
            skipped: false,
            counted_from: None,
            counted: false,
        }
    }

    /// Whether `event` is counted.
    pub(super) fn admits(&mut self, event: &Value) -> bool {
        let Some(since) = self.since else {
            self.counted = true;
            return true;
        };
        let text = event["timestamp"].as_str();
        if let Some(at) = text.and_then(timestamp::epoch_seconds) {
            self.inside = at >= since;
            if self.inside && self.skipped && !self.counted {
                self.counted_from = text.and_then(|text| text.get(MONTH_DAY)).map(str::to_owned);
            }
        }
        match self.inside {
            true => self.counted = true,
            false => self.skipped = true,
        }
        self.inside
    }

    /// Whether the transcript is counted at all: always for the whole of
    /// it, else when one of its entries was in the window.
    pub(super) fn counts_transcript(&self) -> bool {
        self.since.is_none() || self.counted
    }

    /// `MM-DD` of the first entry counted when entries before the window
    /// were left out; `None` when the transcript was counted from its start.
    pub(super) fn counted_from(self) -> Option<String> {
        self.counted_from
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 2026-12-12T00:00:00Z.
    const DEC_12: i64 = 1_797_033_600;

    fn at(time: &str) -> Value {
        json!({"type": "assistant", "timestamp": time})
    }

    #[test]
    fn the_whole_window_counts_every_entry_and_cuts_nothing() {
        let mut cut = Cut::new(Window::Whole);
        assert!(cut.counts_transcript(), "even one with no entry at all");
        assert!(cut.admits(&at("2000-01-01T00:00:00Z")));
        assert!(cut.admits(&json!({})));
        assert!(cut.counts_transcript());
        assert_eq!(cut.counted_from(), None);
    }

    #[test]
    fn entries_before_the_window_are_passed_over_and_the_first_counted_is_named() {
        let mut cut = Cut::new(Window::Since(DEC_12));
        assert!(!cut.admits(&at("2026-12-09T10:00:00Z")));
        assert!(!cut.admits(&json!({})), "no time: with the entry before it");
        assert!(!cut.counts_transcript());
        assert!(
            cut.admits(&at("2026-12-12T00:00:00Z")),
            "the start is inside"
        );
        assert!(cut.admits(&json!({})), "no time: with the entry before it");
        assert!(cut.admits(&at("2026-12-14T00:00:00Z")));
        assert!(cut.counts_transcript());
        assert_eq!(cut.counted_from().as_deref(), Some("12-12"));
    }

    #[test]
    fn a_transcript_entirely_in_the_window_is_counted_from_its_start() {
        let mut cut = Cut::new(Window::Since(DEC_12));
        assert!(cut.admits(&at("2026-12-13T00:00:00Z")));
        assert!(!cut.admits(&at("2026-12-11T23:59:59+00:00")));
        assert!(cut.admits(&at("2026-12-14T00:00:00Z")));
        assert_eq!(
            cut.counted_from(),
            None,
            "an out-of-order entry later on is no cut at the start"
        );
    }

    #[test]
    fn before_any_readable_time_nothing_is_counted() {
        let mut cut = Cut::new(Window::Since(DEC_12));
        assert!(!cut.admits(&json!({"timestamp": "yesterday"})));
        assert!(!cut.admits(&json!({})));
        assert!(!cut.counts_transcript());
    }
}
