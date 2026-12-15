//! Why the prompt's prefix changed in the middle of a session: the rebuilds
//! of the cache that neither expiry nor a compaction explains, named by
//! what Claude Code wrote down between the previous response and the one
//! that rebuilt. Only what the transcripts were seen to show is named
//! (#11); anything else is `unknown`.

use serde::{Serialize, Serializer};
use serde_json::Value;

/// Written when a tool search loads deferred tools into the request: the
/// tool list sent changed. A load usually keeps the cache, but the first
/// load of some servers' tools (claude-in-chrome's) rewrote everything
/// after the system prompt.
const TOOLS_LOADED: &str = "deferred_tools_record";
/// Written when the client builds its prompt anew: a resume, a restart.
const PROMPT_SNAPSHOT: &str = "prompt_snapshot";
/// Written when the server dropped earlier thinking blocks because the
/// prefix it held no longer matched.
const THINKING_DROP: &str = "thinking_drop";
/// The client's own account of what it changed in the history it sent:
/// `none` puts the mismatch on the server's side.
const NO_CLIENT_CHANGE: &str = "none";

/// The text a transcript line must hold to be an attachment read here; the
/// rest are not parsed.
pub const MARKS: [&str; 3] = [TOOLS_LOADED, PROMPT_SNAPSHOT, THINKING_DROP];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChangedCause {
    /// The response came from another model than the one before.
    ModelSwitch,
    /// The client built its prompt anew.
    PromptRebuilt,
    /// Deferred tools were loaded into the tool list.
    ToolsLoaded,
    /// The server lost the prefix while the client changed nothing.
    ServerDropped,
    /// Nothing written down explains it.
    Unknown,
}

impl ChangedCause {
    pub fn name(self) -> &'static str {
        match self {
            ChangedCause::ModelSwitch => "model_switch",
            ChangedCause::PromptRebuilt => "prompt_rebuilt",
            ChangedCause::ToolsLoaded => "tools_loaded",
            ChangedCause::ServerDropped => "server_dropped",
            ChangedCause::Unknown => "unknown",
        }
    }
}

impl Serialize for ChangedCause {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// What was written since the previous response that could change the
/// prefix.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Signals {
    tools_loaded: bool,
    prompt_rebuilt: bool,
    server_dropped: bool,
}

impl Signals {
    /// Notes an `attachment` entry; any other kind of attachment is no signal.
    pub fn on_attachment(&mut self, event: &Value) {
        let attachment = &event["attachment"];
        match attachment["type"].as_str() {
            Some(TOOLS_LOADED) => self.tools_loaded = true,
            Some(PROMPT_SNAPSHOT) => self.prompt_rebuilt = true,
            Some(THINKING_DROP) => {
                self.server_dropped |= attachment["clientChange"]["kinds"] == NO_CLIENT_CHANGE;
            }
            _ => {}
        }
    }

    /// The cause of a changed rebuild. A model switch changes the whole
    /// request and a new prompt everything in it, so each wins over a
    /// narrower change seen with it; the server's account comes last, as
    /// the client may have changed what it did not count as history.
    pub fn cause(&self, model_switched: bool) -> ChangedCause {
        if model_switched {
            ChangedCause::ModelSwitch
        } else if self.prompt_rebuilt {
            ChangedCause::PromptRebuilt
        } else if self.tools_loaded {
            ChangedCause::ToolsLoaded
        } else if self.server_dropped {
            ChangedCause::ServerDropped
        } else {
            ChangedCause::Unknown
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn attachment(kind: &str) -> Value {
        json!({"type": "attachment", "attachment": {"type": kind}})
    }

    fn thinking_drop(kinds: &str) -> Value {
        json!({"type": "attachment", "attachment": {
            "type": THINKING_DROP, "clientChange": {"kinds": kinds}}})
    }

    fn seen(events: &[Value]) -> Signals {
        let mut signals = Signals::default();
        for event in events {
            signals.on_attachment(event);
        }
        signals
    }

    #[test]
    fn each_signal_names_its_cause() {
        let cause = |events: &[Value]| seen(events).cause(false);
        assert_eq!(
            cause(&[attachment(TOOLS_LOADED)]),
            ChangedCause::ToolsLoaded
        );
        assert_eq!(
            cause(&[attachment(PROMPT_SNAPSHOT)]),
            ChangedCause::PromptRebuilt
        );
        assert_eq!(
            cause(&[thinking_drop(NO_CLIENT_CHANGE)]),
            ChangedCause::ServerDropped
        );
        assert_eq!(seen(&[]).cause(true), ChangedCause::ModelSwitch);
    }

    #[test]
    fn nothing_known_is_unknown() {
        let other = [
            attachment("hook_additional_context"),
            attachment("mcp_instructions_delta"),
            json!({"type": "attachment"}),
            thinking_drop("messagesHistoryChanged"),
        ];
        assert_eq!(seen(&other).cause(false), ChangedCause::Unknown);
    }

    #[test]
    fn the_wider_change_wins() {
        let all = [
            attachment(TOOLS_LOADED),
            attachment(PROMPT_SNAPSHOT),
            thinking_drop(NO_CLIENT_CHANGE),
        ];
        assert_eq!(seen(&all).cause(true), ChangedCause::ModelSwitch);
        assert_eq!(seen(&all).cause(false), ChangedCause::PromptRebuilt);
        assert_eq!(
            seen(&all[0..1]).cause(false),
            ChangedCause::ToolsLoaded,
            "tools over the server's account"
        );
        let tools_and_drop = [attachment(TOOLS_LOADED), thinking_drop(NO_CLIENT_CHANGE)];
        assert_eq!(
            seen(&tools_and_drop).cause(false),
            ChangedCause::ToolsLoaded
        );
    }

    #[test]
    fn a_cause_is_written_by_its_name() {
        let all = [
            ChangedCause::ModelSwitch,
            ChangedCause::PromptRebuilt,
            ChangedCause::ToolsLoaded,
            ChangedCause::ServerDropped,
            ChangedCause::Unknown,
        ];
        let written: Vec<String> = all
            .iter()
            .map(|cause| serde_json::to_string(cause).unwrap())
            .collect();
        assert_eq!(
            written,
            [
                "\"model_switch\"",
                "\"prompt_rebuilt\"",
                "\"tools_loaded\"",
                "\"server_dropped\"",
                "\"unknown\""
            ]
        );
    }
}
