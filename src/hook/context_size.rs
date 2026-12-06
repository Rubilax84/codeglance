//! `UserPromptSubmit`: when the session's context grows past a threshold,
//! adds one short note suggesting to compact or hand off to a new session.
//! Once per threshold per session; forgotten when the context drops below
//! the first threshold again (after `/compact` or `/clear`).

use super::board_memory::Memory;
use crate::neighbours::read_tail;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Context size (in tokens) that triggers the first nudge.
pub const FIRST_THRESHOLD: u64 = 180_000;
/// Every additional step of tokens above `FIRST_THRESHOLD` triggers one more nudge.
pub const THRESHOLD_STEP: u64 = 50_000;
/// How much of the transcript's end is read to find the latest usage entry.
pub const TAIL_BYTES: u64 = 512 * 1024;

/// The highest threshold already noted for this session, in its own folder.
const NOTED_FILE: &str = "context-size-noted";

pub struct ContextSize {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
}

impl ContextSize {
    pub fn new(sessions: PathBuf) -> Self {
        ContextSize { sessions }
    }

    /// What to add to the context on `event`, or `None`.
    pub fn notice(&self, event: &Value) -> Option<String> {
        if !self.sessions.is_absolute() {
            return None;
        }
        let path = Path::new(event["transcript_path"].as_str()?);
        let memory = Memory::of(&self.sessions, event)?;
        let tokens = last_usage(path)?;
        let noted = memory
            .read(NOTED_FILE)
            .and_then(|text| text.trim().parse::<u64>().ok());
        let Some(threshold) = threshold_for(tokens) else {
            if noted.is_some() {
                memory.forget(NOTED_FILE);
            }
            return None;
        };
        if noted.is_some_and(|highest| threshold <= highest) {
            return None;
        }
        memory.write(NOTED_FILE, &threshold.to_string());
        Some(render(tokens))
    }
}

/// Context tokens from the last assistant entry with `message.usage` in the tail of `path`.
fn last_usage(path: &Path) -> Option<u64> {
    let tail = read_tail(path, TAIL_BYTES)?;
    tail.lines().rev().find_map(usage_tokens)
}

fn usage_tokens(line: &str) -> Option<u64> {
    if !line.contains("\"usage\"") {
        return None;
    }
    let event: Value = serde_json::from_str(line).ok()?;
    if event["isSidechain"] == true || event["type"] != "assistant" {
        return None;
    }
    let usage = event["message"]["usage"].as_object()?;
    let total = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ]
    .into_iter()
    .filter_map(|field| usage.get(field)?.as_u64())
    .fold(0u64, u64::saturating_add);
    Some(total)
}

fn threshold_for(tokens: u64) -> Option<u64> {
    let above = tokens.checked_sub(FIRST_THRESHOLD)?;
    Some(FIRST_THRESHOLD + (above / THRESHOLD_STEP) * THRESHOLD_STEP)
}

fn render(tokens: u64) -> String {
    let thousands = tokens.saturating_add(500) / 1_000;
    format!(
        "This conversation now holds about {thousands}k tokens of context, and every further \
         step re-reads all of it. Unless the task is nearly done, compact it (/compact) or hand \
         the rest to a new session with a short brief."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    struct Session {
        dir: tempfile::TempDir,
        transcript: PathBuf,
    }

    impl Session {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let transcript = dir.path().join("s1.jsonl");
            Session { dir, transcript }
        }

        fn sessions(&self) -> PathBuf {
            self.dir.path().join("sessions")
        }

        fn write(&self, lines: &[String]) {
            fs::write(&self.transcript, format!("{}\n", lines.join("\n"))).unwrap();
        }

        fn check(&self) -> Option<String> {
            let event = json!({"transcript_path": self.transcript});
            ContextSize::new(self.sessions()).notice(&event)
        }
    }

    fn assistant_usage(input: u64, cache_create: u64, cache_read: u64) -> String {
        json!({
            "type": "assistant",
            "message": {
                "content": [{"type": "text", "text": "ok"}],
                "usage": {
                    "input_tokens": input,
                    "cache_creation_input_tokens": cache_create,
                    "cache_read_input_tokens": cache_read,
                    "output_tokens": 500
                }
            }
        })
        .to_string()
    }

    fn user_line(text: &str) -> String {
        json!({"type": "user", "message": {"content": text}}).to_string()
    }

    #[test]
    fn below_the_first_threshold_adds_nothing() {
        let session = Session::new();
        session.write(&[assistant_usage(10_000, 20_000, 149_999)]);
        assert_eq!(session.check(), None);
        assert!(
            !session.sessions().exists(),
            "below threshold writes no state"
        );
    }

    #[test]
    fn crossing_thresholds_notes_once_per_step_and_resets_below_first() {
        let session = Session::new();

        // Crosses 180k: note with rounded token count.
        session.write(&[assistant_usage(1_000, 6_000, 180_000)]);
        assert_eq!(
            session.check().as_deref(),
            Some(
                "This conversation now holds about 187k tokens of context, and every further \
                 step re-reads all of it. Unless the task is nearly done, compact it (/compact) \
                 or hand the rest to a new session with a short brief."
            )
        );

        // Same threshold again (187k and 229,999): no note.
        assert_eq!(session.check(), None);
        session.write(&[assistant_usage(999, 0, 229_000)]);
        assert_eq!(session.check(), None);

        // Crosses 230k: new note with rounded count (235,600 -> 236k).
        session.write(&[assistant_usage(600, 5_000, 230_000)]);
        let note = session.check().unwrap();
        assert!(note.contains("about 236k tokens"), "{note}");

        // Staying at 230k or dipping to 200k (still >= 180k): no note.
        assert_eq!(session.check(), None);
        session.write(&[assistant_usage(0, 0, 200_000)]);
        assert_eq!(session.check(), None);

        // Dropping below 180k forgets the remembered threshold.
        session.write(&[assistant_usage(1_000, 0, 40_000)]);
        assert_eq!(session.check(), None);
        assert!(!session.sessions().join("s1").join(NOTED_FILE).exists());

        // Growing past 180k again notes again.
        session.write(&[assistant_usage(0, 0, 182_400)]);
        let again = session.check().unwrap();
        assert!(again.contains("about 182k tokens"), "{again}");
    }

    #[test]
    fn missing_unreadable_or_unusable_transcript_adds_nothing() {
        let session = Session::new();
        let hook = ContextSize::new(session.sessions());

        // No transcript_path.
        assert_eq!(hook.notice(&json!({})), None);
        // Relative sessions directory.
        assert_eq!(
            ContextSize::new(PathBuf::new())
                .notice(&json!({"transcript_path": session.transcript})),
            None
        );
        // Missing file.
        assert_eq!(session.check(), None);
        // No usage lines.
        session.write(&[
            user_line("hello"),
            json!({"type": "assistant", "message": {"content": []}}).to_string(),
        ]);
        assert_eq!(session.check(), None);
        // Only garbage lines.
        session.write(&["{not valid json".to_owned(), "also broken".to_owned()]);
        assert_eq!(session.check(), None);
    }

    #[test]
    fn last_assistant_usage_wins_over_following_user_sidechain_and_garbage_lines() {
        let session = Session::new();
        let missing_fields = json!({
            "type": "assistant",
            "message": {"usage": {"cache_read_input_tokens": 191_000}}
        })
        .to_string();
        let sidechain = json!({
            "type": "assistant",
            "isSidechain": true,
            "message": {"usage": {"input_tokens": 5_000}}
        })
        .to_string();
        let no_usage_assistant = json!({
            "type": "assistant",
            "message": {"content": [{"type": "text", "text": "done"}]}
        })
        .to_string();

        session.write(&[
            assistant_usage(10_000, 0, 10_000),
            missing_fields,
            sidechain,
            no_usage_assistant,
            user_line("next prompt"),
            "{truncated last line".to_owned(),
        ]);
        let note = session.check().unwrap();
        assert!(note.contains("about 191k tokens"), "{note}");
    }

    #[test]
    fn a_transcript_larger_than_the_tail_window_still_finds_the_last_usage() {
        let session = Session::new();
        let early = assistant_usage(0, 0, 250_000);
        let filler = json!({
            "type": "user",
            "message": {"content": "x".repeat(TAIL_BYTES as usize + 1024)}
        })
        .to_string();

        // Usage only before the tail window is not read.
        session.write(&[early.clone(), filler.clone()]);
        assert_eq!(session.check(), None);

        // Usage after the filler (inside the tail window) is found.
        let late = assistant_usage(1_000, 2_000, 185_000);
        session.write(&[early, filler, late, user_line("continue")]);
        let note = session.check().unwrap();
        assert!(note.contains("about 188k tokens"), "{note}");
    }

    #[test]
    fn unwritable_state_folder_only_means_noting_again() {
        let session = Session::new();
        fs::write(session.sessions(), "a file where the folder should be").unwrap();
        session.write(&[assistant_usage(0, 0, 185_000)]);
        assert!(session.check().is_some());
        assert!(session.check().is_some());
    }
}
