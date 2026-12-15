//! What a Codex session's responses cost in tokens, from the `token_count`
//! events of its rollout: each response's input, the part of it read from
//! the cache, and its output. Codex records no cache write, so the cost
//! says nothing of writes or rebuilds rather than zero.

use super::super::Cost;
use serde_json::Value;

/// Reads the token counts of one rollout, in order.
#[derive(Default)]
pub(super) struct Usage {
    /// The session's running total at the last count: Codex may write the
    /// same count twice, and the second is no new response.
    total: Option<Value>,
}

impl Usage {
    /// Adds the response `info` (a `token_count`'s) counts to `cost`;
    /// whether it was a new response. One without counts (only the rate
    /// limits) is none.
    pub fn on_count(&mut self, info: &Value, cost: &mut Cost) -> bool {
        let last = &info["last_token_usage"];
        if !last.is_object() {
            return false;
        }
        let total = &info["total_token_usage"];
        if total.is_object() && self.total.as_ref() == Some(total) {
            return false;
        }
        self.total = Some(total.clone());
        let field = |name: &str| last[name].as_u64().unwrap_or_default();
        // Codex's input holds the part read from the cache.
        let read = field("cached_input_tokens");
        cost.input = cost
            .input
            .saturating_add(field("input_tokens").saturating_sub(read));
        cost.read = cost.read.saturating_add(read);
        cost.output = cost.output.saturating_add(field("output_tokens"));
        cost.responses += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn info(input: u64, cached: u64, output: u64, total: u64) -> Value {
        json!({
            "last_token_usage": {"input_tokens": input, "cached_input_tokens": cached, "output_tokens": output},
            "total_token_usage": {"total_tokens": total}
        })
    }

    #[test]
    fn each_response_adds_its_uncached_input_its_cache_read_and_its_output() {
        let mut usage = Usage::default();
        let mut cost = Cost::default();
        assert!(usage.on_count(&info(100, 60, 5, 105), &mut cost));
        assert!(usage.on_count(&info(200, 150, 7, 312), &mut cost));
        assert_eq!(
            (cost.input, cost.read, cost.output, cost.responses),
            (90, 210, 12, 2)
        );
        assert_eq!((cost.write_5m, cost.write_1h), (0, 0));
        assert!(!cost.writes_recorded, "Codex records no write");
        assert_eq!(cost.rebuilds.total(), 0);
    }

    #[test]
    fn a_count_repeated_or_without_usage_is_no_response() {
        let mut usage = Usage::default();
        let mut cost = Cost::default();
        assert!(usage.on_count(&info(10, 0, 1, 11), &mut cost));
        assert!(
            !usage.on_count(&info(10, 0, 1, 11), &mut cost),
            "written twice"
        );
        assert!(!usage.on_count(&Value::Null, &mut cost), "only rate limits");
        assert!(!usage.on_count(&json!({"total_token_usage": {}}), &mut cost));
        assert!(usage.on_count(&info(10, 0, 1, 22), &mut cost));
        assert_eq!(cost.responses, 2);
        let mut usage = Usage::default();
        let untotalled = json!({"last_token_usage": {"input_tokens": 4}});
        assert!(usage.on_count(&untotalled, &mut cost));
        assert!(
            usage.on_count(&untotalled, &mut cost),
            "no total to tell a repeat by"
        );
        assert_eq!(cost.input, 28);
    }
}
