//! Which agent a session was of: each keeps its sessions its own way, and
//! the report tells them apart as well as adding them up.

use serde::Serialize;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    /// Claude Code: a transcript under a configuration's `projects/`.
    #[default]
    Claude,
    /// Codex: a rollout under its directory's `sessions/`.
    Codex,
}

impl Agent {
    /// The name the list and the JSON give it.
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_agent_is_named_the_same_in_text_and_in_json() {
        for agent in [Agent::Claude, Agent::Codex] {
            assert_eq!(
                serde_json::to_value(agent).unwrap(),
                serde_json::json!(agent.name())
            );
        }
        assert_eq!(Agent::Codex.name(), "codex");
    }
}
