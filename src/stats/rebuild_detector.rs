//! Tells which responses of one transcript rebuilt the prompt cache, and
//! why: the first big write is the cold start, and each later one that
//! lost what was cached is put down to expiry, a compaction or a change of
//! the prefix (`changed_cause`).

use super::changed_cause::Signals;
use super::rebuilds::Rebuilds;
use serde_json::Value;

/// A write smaller than this is a top-up of the prompt, not a rebuild.
pub const REBUILD_MIN_TOKENS: u64 = 10_000;
/// A cache entry written for one hour lives that long; one written for
/// five minutes only that.
const TTL_1H_SECONDS: i64 = 3_600;
const TTL_5M_SECONDS: i64 = 300;

/// What a response's usage says of the cache.
#[derive(Debug, Clone, Copy, Default)]
pub struct Response<'a> {
    /// Its number in the transcript, from 1.
    pub number: usize,
    /// When it was made, if its timestamp could be read.
    pub at: Option<i64>,
    pub write_5m: u64,
    pub write_1h: u64,
    pub read: u64,
    /// Whether the usage records a prompt at all: input, read or written
    /// tokens. A line without (a placeholder Claude Code writes itself, or
    /// one written after a compaction for a request made before it) says
    /// nothing of the cache.
    pub records_prompt: bool,
    pub model: Option<&'a str>,
}

impl Response<'_> {
    fn written(&self) -> u64 {
        self.write_5m.saturating_add(self.write_1h)
    }
}

pub struct Detector {
    is_subagent: bool,
    cold_start_passed: bool,
    /// When the previous response was made, if its timestamp could be read.
    previous_at: Option<i64>,
    /// The previous response wrote no 1-hour cache, so its entry lives 5 minutes.
    previous_short_lived: bool,
    /// A compaction summary came after the previous response.
    compacted_since: bool,
    /// The largest prompt cached since the last rebuild, read and written
    /// together: a response that reads all of it lost nothing, however
    /// much more it writes.
    cached: Option<u64>,
    previous_model: Option<String>,
    signals: Signals,
}

impl Detector {
    pub fn new(is_subagent: bool) -> Self {
        Self {
            is_subagent,
            cold_start_passed: false,
            previous_at: None,
            previous_short_lived: false,
            compacted_since: false,
            cached: None,
            previous_model: None,
            signals: Signals::default(),
        }
    }

    /// A compaction summary replaces the history the cache was built on.
    pub fn on_user(&mut self, event: &Value) {
        if event["isCompactSummary"] == true {
            self.compacted_since = true;
        }
    }

    pub fn on_attachment(&mut self, event: &Value) {
        self.signals.on_attachment(event);
    }

    /// Whether the cache of the previous response was gone by `at`. A
    /// missing or unreadable timestamp on either side is never expired.
    fn expired_by(&self, at: Option<i64>) -> bool {
        let (Some(previous), Some(at)) = (self.previous_at, at) else {
            return false;
        };
        let gap = at - previous;
        let ttl = match self.previous_short_lived {
            true => TTL_5M_SECONDS,
            false => TTL_1H_SECONDS,
        };
        gap > ttl
    }

    fn model_switched(&self, model: Option<&str>) -> bool {
        matches!((self.previous_model.as_deref(), model), (Some(before), Some(now)) if before != now)
    }

    /// Counts the rebuild `response` made, if it made one, into `rebuilds`.
    pub fn on_response(&mut self, response: &Response, rebuilds: &mut Rebuilds) {
        if !response.records_prompt {
            return;
        }
        let wrote = response.written();
        let big_write = wrote >= REBUILD_MIN_TOKENS && wrote > response.read;
        let lost = self.cached.is_none_or(|cached| response.read < cached);
        let cold_start = big_write && !self.cold_start_passed;
        let rebuilt = big_write && !cold_start && lost;
        if cold_start {
            self.cold_start_passed = true;
        } else if rebuilt {
            // A compaction wins over expiry: it rewrote the history, so the
            // cache was lost whatever the clock says.
            if self.compacted_since {
                rebuilds.compacted += 1;
            } else if self.expired_by(response.at) {
                rebuilds.expired += 1;
            } else {
                let cause = self.signals.cause(self.model_switched(response.model));
                let listed = (!self.is_subagent).then_some(response.number);
                rebuilds.add_changed(cause, listed);
            }
        }
        let prompt = response.read.saturating_add(wrote);
        self.cached = match self.cached {
            Some(cached) if !cold_start && !rebuilt => Some(cached.max(prompt)),
            _ => Some(prompt),
        };
        self.previous_at = response.at;
        // A response that wrote nothing read the cache the last write made,
        // so that write's lifetime still holds.
        if wrote > 0 {
            self.previous_short_lived = response.write_1h == 0;
        }
        if let Some(model) = response.model {
            self.previous_model = Some(model.to_owned());
        }
        self.compacted_since = false;
        self.signals = Signals::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::changed_cause::ChangedCause;
    use serde_json::json;

    const BIG: u64 = REBUILD_MIN_TOKENS;
    const OPUS: &str = "claude-opus";

    /// A response at second `at` writing `write` tokens for an hour after
    /// reading `read`, from `OPUS`.
    fn response(number: usize, at: i64, write: u64, read: u64) -> Response<'static> {
        Response {
            number,
            at: Some(at),
            write_1h: write,
            read,
            records_prompt: true,
            model: Some(OPUS),
            ..Response::default()
        }
    }

    fn attachment(kind: &str) -> Value {
        json!({"type": "attachment", "attachment": {"type": kind}})
    }

    fn compaction() -> Value {
        json!({"type": "user", "isCompactSummary": true})
    }

    /// A detector past its cold start, with `BIG` cached.
    fn warm() -> (Detector, Rebuilds) {
        let mut detector = Detector::new(false);
        let mut rebuilds = Rebuilds::default();
        detector.on_response(&response(1, 0, BIG, 0), &mut rebuilds);
        (detector, rebuilds)
    }

    fn causes(rebuilds: &Rebuilds) -> Vec<ChangedCause> {
        rebuilds
            .changed_at
            .iter()
            .map(|rebuild| rebuild.cause)
            .collect()
    }

    #[test]
    fn each_cause_seen_before_a_changed_rebuild_is_its_cause() {
        for (kind, cause) in [
            ("deferred_tools_record", ChangedCause::ToolsLoaded),
            ("prompt_snapshot", ChangedCause::PromptRebuilt),
            ("hook_additional_context", ChangedCause::Unknown),
        ] {
            let (mut detector, mut rebuilds) = warm();
            detector.on_attachment(&attachment(kind));
            detector.on_response(&response(2, 10, BIG, 0), &mut rebuilds);
            assert_eq!(causes(&rebuilds), [cause], "{kind}");
            assert_eq!(rebuilds.changed_by_cause, [(cause, 1)].into());
        }
        let (mut detector, mut rebuilds) = warm();
        detector.on_attachment(&json!({"type": "attachment", "attachment": {
            "type": "thinking_drop", "clientChange": {"kinds": "none"}}}));
        detector.on_response(&response(2, 10, BIG, 0), &mut rebuilds);
        assert_eq!(causes(&rebuilds), [ChangedCause::ServerDropped]);
    }

    #[test]
    fn another_model_than_the_previous_response_s_is_a_switch() {
        let (mut detector, mut rebuilds) = warm();
        let other = Response {
            model: Some("claude-fable"),
            ..response(2, 10, BIG, 0)
        };
        detector.on_response(&other, &mut rebuilds);
        let unnamed = Response {
            model: None,
            ..response(3, 20, BIG, 0)
        };
        detector.on_response(&unnamed, &mut rebuilds);
        detector.on_response(&response(4, 30, BIG, 0), &mut rebuilds);
        assert_eq!(
            causes(&rebuilds),
            [
                ChangedCause::ModelSwitch,
                ChangedCause::Unknown,
                ChangedCause::ModelSwitch
            ],
            "no model is no switch, and the last model named stays the one compared"
        );
    }

    #[test]
    fn a_signal_is_spent_by_the_response_after_it() {
        let (mut detector, mut rebuilds) = warm();
        detector.on_attachment(&attachment("deferred_tools_record"));
        detector.on_response(&response(2, 10, 0, BIG), &mut rebuilds);
        detector.on_response(&response(3, 20, BIG, 0), &mut rebuilds);
        assert_eq!(causes(&rebuilds), [ChangedCause::Unknown]);
    }

    #[test]
    fn an_expired_or_compacted_rebuild_has_no_changed_cause() {
        let (mut detector, mut rebuilds) = warm();
        detector.on_attachment(&attachment("deferred_tools_record"));
        detector.on_response(&response(2, 7_200, BIG, 0), &mut rebuilds);
        detector.on_attachment(&attachment("prompt_snapshot"));
        detector.on_user(&compaction());
        detector.on_response(&response(3, 7_210, BIG, 0), &mut rebuilds);
        assert_eq!(
            (rebuilds.expired, rebuilds.compacted, rebuilds.changed),
            (1, 1, 0)
        );
        assert!(rebuilds.changed_by_cause.is_empty());
        assert!(rebuilds.changed_at.is_empty());
    }

    #[test]
    fn a_big_write_that_read_all_that_was_cached_is_growth_not_a_rebuild() {
        let (mut detector, mut rebuilds) = warm();
        // A long tool answer after the prompt cached whole.
        detector.on_response(&response(2, 10, 2 * BIG, BIG), &mut rebuilds);
        // An hour and more later too: what was read was alive.
        detector.on_response(&response(3, 9_000, 4 * BIG, 3 * BIG), &mut rebuilds);
        assert_eq!(rebuilds.total(), 0);
        detector.on_response(&response(4, 9_010, 4 * BIG, 3 * BIG), &mut rebuilds);
        assert_eq!(
            rebuilds.changed, 1,
            "7 x BIG was cached by #3, reading 3 x BIG lost the rest"
        );
    }

    #[test]
    fn what_was_cached_is_the_largest_prompt_since_the_last_rebuild() {
        let (mut detector, mut rebuilds) = warm();
        detector.on_response(&response(2, 10, 1, 3 * BIG), &mut rebuilds);
        detector.on_response(&response(3, 20, 0, BIG), &mut rebuilds);
        // Read 2 x BIG: less than the 3 x BIG + 1 #2 had, more than #3's.
        detector.on_response(&response(4, 30, 3 * BIG, 2 * BIG), &mut rebuilds);
        assert_eq!(rebuilds.changed, 1);
        // The rebuild set what is cached anew: 5 x BIG.
        detector.on_response(&response(5, 40, 6 * BIG, 5 * BIG), &mut rebuilds);
        assert_eq!(rebuilds.changed, 1);
    }

    #[test]
    fn a_compaction_sets_what_is_cached_anew() {
        let mut detector = Detector::new(false);
        let mut rebuilds = Rebuilds::default();
        detector.on_response(&response(1, 0, 5 * BIG, 0), &mut rebuilds);
        detector.on_user(&compaction());
        detector.on_response(&response(2, 10, 2 * BIG, 0), &mut rebuilds);
        // The shorter history read whole and grown is no rebuild.
        detector.on_response(&response(3, 20, 3 * BIG, 2 * BIG), &mut rebuilds);
        assert_eq!((rebuilds.compacted, rebuilds.changed), (1, 0));
    }

    #[test]
    fn a_cold_start_sets_what_is_cached_whatever_came_before() {
        let mut detector = Detector::new(false);
        let mut rebuilds = Rebuilds::default();
        detector.on_response(&response(1, 0, BIG - 1, 9 * BIG), &mut rebuilds);
        detector.on_response(&response(2, 10, 2 * BIG, 0), &mut rebuilds);
        detector.on_response(&response(3, 20, 3 * BIG, 2 * BIG), &mut rebuilds);
        assert_eq!(rebuilds.total(), 0, "#2 is the cold start, #3 grew on it");
    }

    #[test]
    fn a_line_that_records_no_prompt_changes_nothing() {
        let (mut detector, mut rebuilds) = warm();
        detector.on_user(&compaction());
        detector.on_attachment(&attachment("deferred_tools_record"));
        let empty = Response {
            records_prompt: false,
            model: Some("<synthetic>"),
            write_1h: BIG,
            ..response(2, 5_000, 0, 0)
        };
        detector.on_response(&empty, &mut rebuilds);
        assert_eq!(rebuilds, Rebuilds::default());
        detector.on_response(&response(3, 5_010, BIG, 0), &mut rebuilds);
        assert_eq!(
            rebuilds.compacted, 1,
            "the compaction still stands, and the clock did not move to 5000"
        );
        let (mut detector, mut rebuilds) = warm();
        detector.on_response(&empty, &mut rebuilds);
        detector.on_response(&response(3, 5_010, BIG, 0), &mut rebuilds);
        assert_eq!(
            (rebuilds.expired, rebuilds.changed),
            (1, 0),
            "5010 s after #1, not 10 s after the empty line"
        );
        let (mut detector, mut rebuilds) = warm();
        detector.on_response(&empty, &mut rebuilds);
        detector.on_response(&response(3, 10, BIG, 0), &mut rebuilds);
        assert_eq!(
            causes(&rebuilds),
            [ChangedCause::Unknown],
            "its model is no switch"
        );
    }
}
