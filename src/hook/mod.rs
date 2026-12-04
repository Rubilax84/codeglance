//! Claude Code hooks, one command for all of them: `codeglance hook` reads
//! the event on stdin and answers by its name. `read_guard` sends an agent
//! to the outline instead of reading a long file whole; `grep_guard`
//! answers a grep for where a name is defined with the definitions. After a
//! compaction, in the order Claude Code runs them: `after_compact` says
//! how to search the session, `keep_summary` keeps the new summary, and
//! `put_back`, at the next prompt or tool call, puts back from it what the
//! compaction dropped from the context.

mod after_compact;
mod grep_guard;
mod keep_summary;
mod put_back;
mod read_guard;

pub use after_compact::AfterCompact;
pub use grep_guard::{GrepGuard, RESEND_LIMIT};
pub use keep_summary::KeepSummary;
pub use put_back::PutBack;
pub use read_guard::{LONG_FILE_LINES, MOST_OF_A_FILE_PERCENT, ReadGuard, refusal_output};

use crate::embed::Embedder;
use crate::recall::{Recall, sessions_dir};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

const PRE_TOOL_USE: &str = "PreToolUse";
/// The tool both guards read the command line of.
const BASH_TOOL: &str = "Bash";
/// Where both guards follow a `cd ~` to.
const HOME: &str = "HOME";
const POST_COMPACT: &str = "PostCompact";
const SESSION_START: &str = "SessionStart";
const USER_PROMPT_SUBMIT: &str = "UserPromptSubmit";
const POST_TOOL_USE: &str = "PostToolUse";
/// How long the hooks after a compaction may embed entries, so the searches
/// after them find them embedded; their own timeouts must be longer.
pub const AFTER_COMPACT_BUDGET: Duration = Duration::from_secs(20);

/// The home directory of the agent's shell, as both guards follow a `cd ~`.
fn home() -> Option<std::path::PathBuf> {
    std::env::var_os(HOME).map(std::path::PathBuf::from)
}

/// The hook's answer to `event`, or `None` to let it go as it would.
/// `embedder` is only asked for when an answer needs it.
pub fn answer(
    event: &Value,
    embedder: impl FnOnce() -> Option<Arc<dyn Embedder>>,
) -> Option<Value> {
    match event["hook_event_name"].as_str()? {
        PRE_TOOL_USE => ReadGuard::standard()
            .refusal(event)
            .or_else(|| GrepGuard.refusal(event))
            .map(|reason| refusal_output(&reason)),
        POST_COMPACT => {
            KeepSummary::new(sessions_dir().unwrap_or_default()).keep(event);
            None
        }
        SESSION_START => AfterCompact::new(Recall::standard(embedder(), AFTER_COMPACT_BUDGET))
            .context(event)
            .map(|text| context_output(SESSION_START, &text)),
        name @ (USER_PROMPT_SUBMIT | POST_TOOL_USE) => {
            PutBack::due(event, &sessions_dir().unwrap_or_default())?
                .context(&Recall::standard(embedder(), AFTER_COMPACT_BUDGET))
                .map(|text| context_output(name, &text))
        }
        _ => None,
    }
}

/// The hook's answer on stdout that adds `text` to the context.
pub fn context_output(event: &str, text: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": event,
            "additionalContext": text,
        }
    })
}
