//! Claude Code hooks, one command for all of them: `codeglance hook` reads
//! the event on stdin and answers by its name. `read_guard` sends an agent
//! to the outline instead of reading a long file whole; `keep_summary`
//! keeps a compaction's summary, and `after_compact`, run next, puts back
//! from it what the compaction dropped from the context.

mod after_compact;
mod keep_summary;
mod read_guard;

pub use after_compact::{AfterCompact, context_output};
pub use keep_summary::KeepSummary;
pub use read_guard::{LONG_FILE_LINES, ReadGuard, refusal_output};

use crate::embed::Embedder;
use crate::recall::{Recall, sessions_dir};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

const PRE_TOOL_USE: &str = "PreToolUse";
const POST_COMPACT: &str = "PostCompact";
const SESSION_START: &str = "SessionStart";
/// How long the hook after a compaction may embed entries, so the searches
/// after it find them embedded; the hook's own timeout must be longer.
pub const AFTER_COMPACT_BUDGET: Duration = Duration::from_secs(20);

/// The hook's answer to `event`, or `None` to let it go as it would.
/// `embedder` is only asked for when an answer needs it.
pub fn answer(
    event: &Value,
    embedder: impl FnOnce() -> Option<Arc<dyn Embedder>>,
) -> Option<Value> {
    match event["hook_event_name"].as_str()? {
        PRE_TOOL_USE => ReadGuard::standard()
            .refusal(event)
            .map(|reason| refusal_output(&reason)),
        POST_COMPACT => {
            KeepSummary::new(sessions_dir().unwrap_or_default()).keep(event);
            None
        }
        SESSION_START => AfterCompact::new(Recall::standard(embedder(), AFTER_COMPACT_BUDGET))
            .context(event)
            .map(|text| context_output(&text)),
        _ => None,
    }
}
