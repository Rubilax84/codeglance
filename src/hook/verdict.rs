//! What a guard makes of a `PreToolUse` call it judges: refuse it, or let
//! it run with a note added to the context beside its result. A note never
//! approves anything: the answer carries no `permissionDecision`, so the
//! call goes through the user's permission rules as it would without it.

use super::{PRE_TOOL_USE, context_output, refusal_output};
use serde_json::Value;

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The call does not run; the reason is shown to the agent.
    Refuse(String),
    /// The call runs as asked; the text is added to the context.
    Note(String),
}

impl Verdict {
    /// The hook's answer on stdout.
    pub fn output(&self) -> Value {
        match self {
            Verdict::Refuse(reason) => refusal_output(reason),
            Verdict::Note(text) => context_output(PRE_TOOL_USE, text),
        }
    }
}
