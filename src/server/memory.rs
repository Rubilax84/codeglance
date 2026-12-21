//! Per-connection, per-root receipts. Only complete replies are eligible.
//! A new connection, eviction, or an explicit empty seen list restores source.
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LIMIT: usize = 128;
const AGE: Duration = Duration::from_secs(600);

#[derive(Default)]
pub(crate) struct Memory(Mutex<VecDeque<(String, Instant)>>);

impl Memory {
    pub fn seen(&self) -> Vec<String> {
        self.0
            .lock()
            .map(|ids| {
                ids.iter()
                    .filter(|(_, t)| t.elapsed() < AGE)
                    .map(|(id, _)| id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn remember(&self, text: &str, issued: Vec<String>) {
        if issued.is_empty() || crate::fit::fit(text) != text {
            return;
        }
        if let Ok(mut ids) = self.0.lock() {
            for id in issued {
                ids.retain(|(prior, _)| *prior != id);
                ids.push_back((id, Instant::now()));
                if ids.len() > LIMIT {
                    ids.pop_front();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eviction_and_truncation_never_suppress_unseen_code() {
        let memory = Memory::default();
        memory.remember(
            &"x".repeat(crate::fit::MAX_LINE_CHARS + 1),
            vec!["clipped".into()],
        );
        assert!(memory.seen().is_empty());
        memory.remember("ok", (0..=LIMIT).map(|i| i.to_string()).collect());
        assert_eq!(memory.seen().len(), LIMIT);
        assert_eq!(memory.seen()[0], "1");
    }
}
