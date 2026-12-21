//! Per-connection, per-root receipts. Only complete replies are eligible.
//! A new connection, eviction, or an explicit empty seen list restores source.
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LIMIT: usize = 128;
const AGE: Duration = Duration::from_secs(600);

#[derive(Default)]
pub(crate) struct Memory {
    receipts: Mutex<VecDeque<(String, Instant)>>,
    work: Mutex<Work>,
}

#[derive(Default)]
struct Work {
    files: VecDeque<String>,
    decisions: VecDeque<String>,
    changes: VecDeque<String>,
}

fn recent(items: &mut VecDeque<String>, value: String, limit: usize) {
    items.retain(|s| s != &value);
    items.push_front(value);
    items.truncate(limit);
}

impl Memory {
    pub fn record(&self, text: &str, delivery: crate::tools::Delivery) {
        if crate::fit::fit(text) != text {
            return;
        }
        if let Ok(mut work) = self.work.lock() {
            for path in delivery.paths {
                recent(&mut work.files, path, 24);
            }
        }
        self.remember(text, delivery.ids);
    }

    pub fn summary(
        &self,
        repo: &crate::repo::Repo,
        decision: Option<&str>,
    ) -> anyhow::Result<String> {
        use crate::shown::echoed;
        let changes = crate::diff::since(repo, "HEAD");
        let mut work = self
            .work
            .lock()
            .map_err(|_| anyhow::anyhow!("session history unavailable"))?;
        if let Some(note) = decision {
            let note = note.trim();
            anyhow::ensure!(
                !note.is_empty()
                    && note.chars().count() <= 240
                    && !note.chars().any(char::is_control),
                "one decision of 1 to 240 plain characters"
            );
            recent(&mut work.decisions, note.to_owned(), 8);
        }
        let mut lines = vec!["Session history (reference only)".to_owned()];
        for note in &work.decisions {
            lines.push(format!("Decision  {}", crate::shown::cut(note, 240)));
        }
        for path in &work.files {
            lines.push(format!("Read  {}", echoed(path)));
        }
        match changes {
            Ok(paths) => {
                for path in work.changes.iter().filter(|p| !paths.contains_key(*p)) {
                    lines.push(format!("Previously changed  {}", echoed(path)));
                }
                for path in paths.keys().take(24) {
                    recent(&mut work.changes, path.clone(), 24);
                    lines.push(format!("Changed since HEAD  {}", echoed(path)));
                }
                if paths.len() > 24 {
                    lines.push(format!("{} more changed files", paths.len() - 24));
                }
            }
            Err(_) => lines.push("Changes since HEAD unavailable".into()),
        }
        Ok(lines.join("\n"))
    }

    pub fn seen(&self) -> Vec<String> {
        self.receipts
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
        if let Ok(mut ids) = self.receipts.lock() {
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
