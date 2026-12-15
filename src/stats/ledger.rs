//! The calls of one session waiting for their answers: each call counted
//! as it is made, and its answer's bytes added under the call's kind when
//! the answer comes, whatever agent wrote them down.

use super::{Call, Counts, read_file, read_group};
use serde_json::Value;
use std::collections::HashMap;

enum Detail {
    None,
    Other(String),
    ReadExt(&'static str),
}

struct Asked {
    kind: &'static str,
    detail: Detail,
}

#[derive(Default)]
pub(super) struct Ledger {
    asked: HashMap<String, Asked>,
}

impl Ledger {
    /// Counts the breakdown of `call`, the tool `name` given `input`, and
    /// keeps it under `id` for its answer; one without an id waits for none.
    pub fn ask(
        &mut self,
        id: Option<&str>,
        name: &str,
        input: &Value,
        call: &Call,
        counts: &mut Counts,
    ) {
        let detail = match call {
            Call::Other(key) => Detail::Other(key.clone()),
            Call::ReadWhole | Call::ReadRange => {
                let ext = read_group(&read_file(name, input));
                counts.breakdown.add_read_call(ext);
                Detail::ReadExt(ext)
            }
            _ => Detail::None,
        };
        if let Some(id) = id {
            let kind = call.kind();
            self.asked.insert(id.to_owned(), Asked { kind, detail });
        }
    }

    /// Adds the `bytes` an answer to `id` holds under its call's kind;
    /// whether a call of this session was waiting for it. Each call is
    /// answered once: a second answer to it, or one to a call never made,
    /// counts nowhere.
    pub fn answer(&mut self, id: &str, bytes: u64, counts: &mut Counts) -> bool {
        let Some(call) = self.asked.remove(id) else {
            return false;
        };
        counts.add_output(call.kind, bytes);
        match call.detail {
            Detail::Other(key) => counts.breakdown.add_other_bytes(&key, bytes),
            Detail::ReadExt(ext) => counts.breakdown.add_read_bytes(ext, bytes),
            Detail::None => {}
        }
        true
    }
}

/// The text of an answer: a string, or the text of its parts (a picture
/// has none).
pub(super) fn text_bytes(content: &Value) -> u64 {
    let bytes = match content {
        Value::String(text) => text.len(),
        Value::Array(parts) => parts
            .iter()
            .map(|part| part["text"].as_str().map_or(0, str::len))
            .sum(),
        _ => 0,
    };
    bytes as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::classify;
    use serde_json::json;

    #[test]
    fn an_answer_counts_once_under_its_call_and_one_to_no_call_nowhere() {
        let mut ledger = Ledger::default();
        let mut counts = Counts::default();
        let input = json!({"command": "cat a.rs"});
        let call = classify("Bash", &input);
        ledger.ask(Some("c1"), "Bash", &input, &call, &mut counts);
        let other = json!({"command": "cargo test"});
        let built = classify("Bash", &other);
        ledger.ask(Some("c2"), "Bash", &other, &built, &mut counts);
        ledger.ask(None, "Grep", &json!({}), &Call::Grep, &mut counts);
        assert!(ledger.answer("c1", 10, &mut counts));
        assert!(!ledger.answer("c1", 10, &mut counts), "answered already");
        assert!(!ledger.answer("never", 7, &mut counts));
        assert!(ledger.answer("c2", 3, &mut counts));
        assert_eq!(counts.output.get("read_whole"), Some(&10));
        assert_eq!(counts.output.get("other"), Some(&3));
        assert_eq!(counts.output.len(), 2);
        assert_eq!(counts.breakdown.read_by_ext["code"].bytes, 10);
        assert_eq!(counts.breakdown.other["cargo"].bytes, 3);
    }

    #[test]
    fn an_answer_s_text_is_its_string_or_its_parts_text() {
        assert_eq!(text_bytes(&json!("abc")), 3);
        assert_eq!(
            text_bytes(&json!([{"text": "ab"}, {"image": 1}, {"text": "c"}])),
            3
        );
        assert_eq!(text_bytes(&json!(null)), 0);
    }
}
