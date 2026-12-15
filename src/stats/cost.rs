//! What a session cost in prompt-cache terms, read from its transcript
//! alone: the tokens of every API response by how they were billed, a
//! weighted total of them, and the responses that rebuilt the cache.

use super::rebuild_detector::{Detector, Response};
use super::rebuilds::Rebuilds;
use super::timestamp;
use serde_json::Value;
use std::collections::HashSet;

/// Anthropic's price of a token relative to a plain input token. The same
/// ratios hold for every Claude model, so the total needs no model table.
const INPUT_WEIGHT: f64 = 1.0;
/// A write into the 5-minute cache costs a quarter more than input.
const WRITE_5M_WEIGHT: f64 = 1.25;
/// A write into the 1-hour cache costs double.
const WRITE_1H_WEIGHT: f64 = 2.0;
/// A cache read costs a tenth.
const READ_WEIGHT: f64 = 0.1;
/// An output token costs five input tokens.
const OUTPUT_WEIGHT: f64 = 5.0;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Cost {
    pub input: u64,
    pub write_5m: u64,
    pub write_1h: u64,
    pub read: u64,
    pub output: u64,
    /// Responses that carried usage, each counted once.
    pub responses: usize,
    /// The rebuilds after the cold start, by cause.
    pub rebuilds: Rebuilds,
    /// Whether the responses told their cache writes apart, and so the
    /// rebuilds: Claude's do, Codex's record only what was read.
    pub writes_recorded: bool,
}

impl Cost {
    /// The tokens in input-token equivalents, not dollars.
    pub fn weighted(&self) -> u64 {
        let total = self.input as f64 * INPUT_WEIGHT
            + self.write_5m as f64 * WRITE_5M_WEIGHT
            + self.write_1h as f64 * WRITE_1H_WEIGHT
            + self.read as f64 * READ_WEIGHT
            + self.output as f64 * OUTPUT_WEIGHT;
        total.round() as u64
    }

    /// Whether responses carried usage but no cache writes: then the
    /// writes and the rebuilds are not known, rather than none.
    pub fn writes_unknown(&self) -> bool {
        self.responses > 0 && !self.writes_recorded
    }

    pub fn merge(&mut self, other: &Cost) {
        self.input = self.input.saturating_add(other.input);
        self.write_5m = self.write_5m.saturating_add(other.write_5m);
        self.write_1h = self.write_1h.saturating_add(other.write_1h);
        self.read = self.read.saturating_add(other.read);
        self.output = self.output.saturating_add(other.output);
        self.responses = self.responses.saturating_add(other.responses);
        self.rebuilds.merge(&other.rebuilds);
        self.writes_recorded |= other.writes_recorded;
    }
}

/// Reads the responses of one transcript, in order.
pub struct Tracker {
    seen: HashSet<String>,
    responses: usize,
    rebuilds: Detector,
}

impl Tracker {
    pub fn new(is_subagent: bool) -> Self {
        Self {
            seen: HashSet::new(),
            responses: 0,
            rebuilds: Detector::new(is_subagent),
        }
    }

    pub fn on_user(&mut self, event: &Value) {
        self.rebuilds.on_user(event);
    }

    pub fn on_attachment(&mut self, event: &Value) {
        self.rebuilds.on_attachment(event);
    }

    /// Adds the usage of an assistant event to `cost`. One response is
    /// written as several lines, one per content block, each repeating the
    /// same usage: only the first line of a `message.id` counts.
    pub fn on_assistant(&mut self, event: &Value, cost: &mut Cost) {
        let message = &event["message"];
        let usage = &message["usage"];
        if !usage.is_object() {
            return;
        }
        if let Some(id) = message["id"].as_str()
            && !self.seen.insert(id.to_owned())
        {
            return;
        }
        let field = |name: &str| usage[name].as_u64().unwrap_or_default();
        let written = field("cache_creation_input_tokens");
        let split = &usage["cache_creation"];
        // An older transcript has no split: its write is counted as 5m.
        let (write_5m, write_1h) = match split.is_object() {
            true => (
                split["ephemeral_5m_input_tokens"]
                    .as_u64()
                    .unwrap_or_default(),
                split["ephemeral_1h_input_tokens"]
                    .as_u64()
                    .unwrap_or_default(),
            ),
            false => (written, 0),
        };
        let read = field("cache_read_input_tokens");
        let input = field("input_tokens");
        cost.input = cost.input.saturating_add(input);
        cost.write_5m = cost.write_5m.saturating_add(write_5m);
        cost.write_1h = cost.write_1h.saturating_add(write_1h);
        cost.read = cost.read.saturating_add(read);
        cost.output = cost.output.saturating_add(field("output_tokens"));
        cost.responses += 1;
        cost.writes_recorded = true;
        self.responses += 1;
        let response = Response {
            number: self.responses,
            at: event["timestamp"]
                .as_str()
                .and_then(timestamp::epoch_seconds),
            write_5m,
            write_1h,
            read,
            records_prompt: input > 0 || read > 0 || written > 0,
            model: message["model"].as_str(),
        };
        self.rebuilds.on_response(&response, &mut cost.rebuilds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::rebuild_detector::REBUILD_MIN_TOKENS;
    use serde_json::json;

    fn response(id: &str, input: u64, w5: u64, w1: u64, read: u64, output: u64) -> Value {
        json!({"type": "assistant", "message": {"id": id, "usage": {
            "input_tokens": input,
            "cache_creation_input_tokens": w5 + w1,
            "cache_read_input_tokens": read,
            "output_tokens": output,
            "cache_creation": {
                "ephemeral_5m_input_tokens": w5,
                "ephemeral_1h_input_tokens": w1
            }
        }}})
    }

    /// The response numbers of the listed changed rebuilds.
    fn listed(cost: &Cost) -> Vec<usize> {
        cost.rebuilds
            .changed_at
            .iter()
            .map(|rebuild| rebuild.at)
            .collect()
    }

    fn run(events: &[Value]) -> Cost {
        let mut cost = Cost::default();
        let mut tracker = Tracker::new(false);
        for event in events {
            tracker.on_assistant(event, &mut cost);
        }
        cost
    }

    const BIG: u64 = REBUILD_MIN_TOKENS;

    #[test]
    fn a_response_written_as_several_lines_counts_once() {
        let line = response("msg_1", 1, 2, 3, 4, 5);
        let cost = run(&[line.clone(), line, response("msg_2", 1, 0, 0, 0, 0)]);
        assert_eq!((cost.input, cost.output, cost.responses), (2, 5, 2));
        assert_eq!((cost.write_5m, cost.write_1h, cost.read), (2, 3, 4));
    }

    #[test]
    fn the_write_is_split_into_five_minutes_and_one_hour() {
        let cost = run(&[response("a", 0, 7, 11, 0, 0)]);
        assert_eq!((cost.write_5m, cost.write_1h), (7, 11));
    }

    #[test]
    fn a_write_without_the_split_counts_as_five_minutes() {
        let old = json!({"type": "assistant", "message": {"id": "a", "usage": {
            "input_tokens": 1, "cache_creation_input_tokens": 9,
            "cache_read_input_tokens": 0, "output_tokens": 1}}});
        let cost = run(&[old]);
        assert_eq!((cost.write_5m, cost.write_1h), (9, 0));
    }

    #[test]
    fn the_weighted_total_prices_each_kind_by_its_ratio() {
        let cost = Cost {
            input: 100,
            write_5m: 100,
            write_1h: 100,
            read: 100,
            output: 100,
            ..Cost::default()
        };
        // 100 + 125 + 200 + 10 + 500
        assert_eq!(cost.weighted(), 935);
    }

    #[test]
    fn the_first_big_write_is_the_cold_start_and_the_next_ones_are_rebuilds() {
        let cost = run(&[
            response("a", 0, BIG, 0, 0, 0),
            response("b", 0, 0, 0, 50_000, 0),
            response("c", 0, 0, BIG, 0, 0),
            response("d", 0, BIG + 1, 0, 0, 0),
        ]);
        assert_eq!(cost.rebuilds.total(), 2);
        assert_eq!(listed(&cost), vec![3, 4]);
    }

    #[test]
    fn a_write_below_the_threshold_is_no_rebuild_and_no_cold_start() {
        let cost = run(&[
            response("a", 0, BIG - 1, 0, 0, 0),
            response("b", 0, BIG, 0, 0, 0),
            response("c", 0, BIG, 0, 0, 0),
        ]);
        // b is the cold start, only c is a rebuild.
        assert_eq!((cost.rebuilds.total(), listed(&cost)), (1, vec![3]));
    }

    #[test]
    fn a_write_not_larger_than_the_read_is_no_rebuild() {
        let cost = run(&[
            response("a", 0, BIG, 0, 0, 0),
            response("b", 0, BIG, 0, BIG, 0),
            response("c", 0, BIG, 0, BIG + 1, 0),
        ]);
        assert_eq!(cost.rebuilds.total(), 0);
    }

    #[test]
    fn only_the_first_rebuilds_are_listed_and_a_subagent_lists_none() {
        let events: Vec<Value> = (0..9)
            .map(|n| response(&format!("m{n}"), 0, BIG, 0, 0, 0))
            .collect();
        let main = run(&events);
        assert_eq!(main.rebuilds.changed, 8);
        assert_eq!(listed(&main), vec![2, 3, 4, 5, 6]);
        let mut sub = Cost::default();
        let mut tracker = Tracker::new(true);
        for event in &events {
            tracker.on_assistant(event, &mut sub);
        }
        assert_eq!(
            (sub.rebuilds.changed, sub.rebuilds.changed_at.len()),
            (8, 0)
        );
    }

    #[test]
    fn a_response_without_usage_adds_nothing() {
        let bare = json!({"type": "assistant", "message": {"id": "a", "content": []}});
        assert_eq!(run(&[bare]), Cost::default());
    }

    /// A response at `at` seconds after midnight, 2026-12-10, writing `w5`
    /// to the 5-minute cache and `w1` to the 1-hour one.
    fn timed(id: &str, at: u64, w5: u64, w1: u64) -> Value {
        let mut event = response(id, 0, w5, w1, 0, 0);
        event["timestamp"] = json!(format!(
            "2026-12-10T{:02}:{:02}:{:02}Z",
            at / 3_600,
            at / 60 % 60,
            at % 60
        ));
        event
    }

    /// A response at `at` that wrote nothing and read `read` from the cache.
    fn reading(id: &str, at: u64, read: u64) -> Value {
        let mut event = timed(id, at, 0, 0);
        event["message"]["usage"]["cache_read_input_tokens"] = json!(read);
        event
    }

    fn causes(events: &[Value]) -> (usize, usize, usize) {
        let cost = run(events);
        (
            cost.rebuilds.expired,
            cost.rebuilds.compacted,
            cost.rebuilds.changed,
        )
    }

    fn compaction() -> Value {
        json!({"type": "user", "isCompactSummary": true})
    }

    #[test]
    fn after_a_five_minute_write_the_cache_is_gone_past_five_minutes() {
        let at_limit = [timed("a", 0, BIG, 0), timed("b", 300, BIG, 0)];
        assert_eq!(causes(&at_limit), (0, 0, 1), "exactly 5 minutes is alive");
        let past = [timed("a", 0, BIG, 0), timed("b", 301, BIG, 0)];
        assert_eq!(causes(&past), (1, 0, 0));
    }

    #[test]
    fn a_response_writing_nothing_keeps_the_lifetime_of_the_last_write() {
        let kept = [
            timed("a", 0, 0, BIG),
            reading("b", 600, BIG),
            timed("c", 1_200, BIG, 0),
        ];
        assert_eq!(causes(&kept), (0, 0, 1), "the 1h write still holds");
    }

    #[test]
    fn token_sums_saturate_instead_of_wrapping() {
        let mut huge = response("a", u64::MAX, 0, 0, 0, 0);
        huge["message"]["usage"]["input_tokens"] = json!(u64::MAX);
        let cost = run(&[huge, response("b", 5, 0, 0, 0, 0)]);
        assert_eq!(cost.input, u64::MAX);
        let mut all = cost.clone();
        all.merge(&cost);
        assert_eq!(all.input, u64::MAX);
    }

    #[test]
    fn after_a_one_hour_write_the_cache_lives_an_hour() {
        let alive = [timed("a", 0, 0, BIG), timed("b", 3_599, BIG, 0)];
        assert_eq!(causes(&alive), (0, 0, 1), "past 5 minutes, but 1h is alive");
        let at_limit = [timed("a", 0, 0, BIG), timed("b", 3_600, BIG, 0)];
        assert_eq!(causes(&at_limit), (0, 0, 1), "exactly an hour is alive");
        let past = [timed("a", 0, 0, BIG), timed("b", 3_601, BIG, 0)];
        assert_eq!(causes(&past), (1, 0, 0));
    }

    #[test]
    fn the_gap_runs_from_the_previous_response_whatever_it_wrote() {
        let events = [
            timed("a", 0, BIG, 0),
            reading("b", 1_000, BIG),
            timed("c", 1_100, BIG, 0),
        ];
        assert_eq!(causes(&events), (0, 0, 1), "100 s after b, not 1100 s");
    }

    #[test]
    fn a_missing_or_unreadable_timestamp_is_never_expired() {
        let mut no_time = timed("b", 9_000, BIG, 0);
        no_time.as_object_mut().unwrap().remove("timestamp");
        assert_eq!(causes(&[timed("a", 0, BIG, 0), no_time]), (0, 0, 1));
        let mut bad = timed("b", 9_000, BIG, 0);
        bad["timestamp"] = json!("yesterday");
        assert_eq!(causes(&[timed("a", 0, BIG, 0), bad]), (0, 0, 1));
        let mut first_unread = timed("a", 0, BIG, 0);
        first_unread["timestamp"] = json!("x");
        assert_eq!(
            causes(&[first_unread, timed("b", 9_000, BIG, 0)]),
            (0, 0, 1)
        );
    }

    #[test]
    fn a_compaction_since_the_previous_response_is_the_cause() {
        let mut tracker = Tracker::new(false);
        let mut cost = Cost::default();
        tracker.on_assistant(&timed("a", 0, BIG, 0), &mut cost);
        tracker.on_user(&compaction());
        tracker.on_assistant(&timed("b", 10, BIG, 0), &mut cost);
        tracker.on_assistant(&timed("c", 20, BIG, 0), &mut cost);
        assert_eq!(
            (
                cost.rebuilds.expired,
                cost.rebuilds.compacted,
                cost.rebuilds.changed
            ),
            (0, 1, 1),
            "the flag is spent by one response"
        );
        assert_eq!(listed(&cost), vec![3]);
    }

    #[test]
    fn a_line_whose_usage_records_no_prompt_leaves_the_compaction_standing() {
        // Written after a compaction for a request made before it: zeros
        // at the top, the old prompt's write only in the split.
        let mut in_flight = timed("b", 10, 0, 902);
        in_flight["message"]["usage"]["cache_creation_input_tokens"] = json!(0);
        let mut tracker = Tracker::new(false);
        let mut cost = Cost::default();
        tracker.on_assistant(&timed("a", 0, BIG, 0), &mut cost);
        tracker.on_user(&compaction());
        tracker.on_assistant(&in_flight, &mut cost);
        tracker.on_assistant(&timed("c", 20, BIG, 0), &mut cost);
        assert_eq!((cost.rebuilds.compacted, cost.rebuilds.changed), (1, 0));
        assert_eq!(cost.write_1h, 902, "its tokens still count");
    }

    #[test]
    fn a_response_with_only_uncached_input_still_moves_the_clock() {
        let mut uncached = timed("b", 200, 0, 0);
        uncached["message"]["usage"]["input_tokens"] = json!(3);
        let events = [timed("a", 0, BIG, 0), uncached, timed("c", 400, BIG, 0)];
        assert_eq!(causes(&events), (0, 0, 1), "200 s after b, not 400 s");
    }

    #[test]
    fn a_compaction_wins_over_expiry_and_a_plain_user_line_is_no_compaction() {
        let mut tracker = Tracker::new(false);
        let mut cost = Cost::default();
        tracker.on_assistant(&timed("a", 0, BIG, 0), &mut cost);
        tracker.on_user(&compaction());
        tracker.on_assistant(&timed("b", 7_200, BIG, 0), &mut cost);
        assert_eq!((cost.rebuilds.expired, cost.rebuilds.compacted), (0, 1));
        tracker.on_user(&json!({"type": "user", "isCompactSummary": false}));
        tracker.on_user(&json!({"type": "user"}));
        tracker.on_assistant(&timed("c", 14_400, BIG, 0), &mut cost);
        assert_eq!((cost.rebuilds.expired, cost.rebuilds.compacted), (1, 1));
    }
}
