//! `SessionStart` after a compaction: says where the whole session is and
//! how to search it, and embeds the entries not embedded yet while the
//! compaction is still being waited for, so `put_back` at the next prompt
//! or tool call only embeds its questions. It puts back no entries itself:
//! Claude Code runs it before `PostCompact`, the hook that gets the new
//! summary, and writes that summary to the transcript after both, so the
//! only summary here would be the one of the compaction before.

use crate::recall::{Recall, session_name, vectors};
use crate::store::PRUNE_AGE;
use crate::transcript;
use serde_json::Value;
use std::path::Path;

const SOURCE_COMPACT: &str = "compact";

pub struct AfterCompact {
    recall: Recall,
}

impl AfterCompact {
    pub fn new(recall: Recall) -> Self {
        AfterCompact { recall }
    }

    /// What to add to the context after a compaction, or `None` for any
    /// other start or a transcript it may not read.
    pub fn context(&self, event: &Value) -> Option<String> {
        if event["source"] != SOURCE_COMPACT {
            return None;
        }
        let path = transcript::allowed(Path::new(event["transcript_path"].as_str()?)).ok()?;
        let jsonl = std::fs::read_to_string(&path).ok()?;
        self.recall
            .warm(&session_name(&path), &transcript::entries(&jsonl));
        vectors::prune(self.recall.sessions(), PRUNE_AGE);
        Some(note(&path))
    }
}

fn note(path: &Path) -> String {
    let path = path.display();
    format!(
        "Nothing from before the compaction is lost: the whole session is in {path}. \
         Before working out again a command, a path, a number or a decision, look it up: \
         `codeglance recall \"<what you need>\" --transcript {path}` lists the entries \
         that match, `codeglance recall --show <number> --transcript {path}` prints one whole."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embed::Embedder;
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[derive(Default)]
    struct Counting(AtomicUsize);

    impl Embedder for Counting {
        fn id(&self) -> &str {
            "counting"
        }
        fn dims(&self) -> usize {
            1
        }
        fn embed_code(&self, texts: &[&str]) -> anyhow::Result<Vec<Vec<f32>>> {
            self.0.fetch_add(texts.len(), Ordering::SeqCst);
            Ok(texts.iter().map(|_| vec![1.0]).collect())
        }
        fn embed_query(&self, _: &str) -> anyhow::Result<Vec<f32>> {
            Ok(vec![1.0])
        }
    }

    #[test]
    fn the_start_after_a_compaction_embeds_the_session_ahead_of_its_search() {
        let home = tempfile::tempdir().unwrap();
        let slug = home.path().join(".claude/projects/-repo");
        std::fs::create_dir_all(&slug).unwrap();
        let file = slug.join("5e551on.jsonl");
        let said = |text: &str| json!({"type": "user", "message": {"content": text}}).to_string();
        std::fs::write(&file, [said("one"), said("two")].join("\n")).unwrap();
        let embedder = Arc::new(Counting::default());
        let sessions = home.path().join(".cache/codeglance/sessions");
        let hook = AfterCompact::new(Recall::new(
            Some(embedder.clone()),
            sessions,
            Duration::from_secs(60),
        ));
        let event = json!({"source": "compact", "transcript_path": file});
        assert!(hook.context(&event).unwrap().contains("codeglance recall"));
        assert_eq!(embedder.0.load(Ordering::SeqCst), 2);
    }
}
