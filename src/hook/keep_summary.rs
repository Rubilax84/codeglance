//! `PostCompact`: the summary arrives with the event, before Claude Code
//! writes it to the transcript. It is kept for `after_compact`, which runs
//! next and would otherwise read the summary of the compaction before.

use crate::recall::handoff::SummaryHandoff;
use crate::recall::session_name;
use crate::transcript;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct KeepSummary {
    sessions: PathBuf,
}

impl KeepSummary {
    pub fn new(sessions: PathBuf) -> Self {
        KeepSummary { sessions }
    }

    /// Keeps the event's summary for its session; nothing for a
    /// transcript it may not read.
    pub fn keep(&self, event: &Value) {
        let Some(path) = event["transcript_path"].as_str() else {
            return;
        };
        let Ok(path) = transcript::allowed(Path::new(path)) else {
            return;
        };
        if let Some(handoff) = SummaryHandoff::at(&self.sessions, &session_name(&path)) {
            handoff.put(event["compact_summary"].as_str().unwrap_or_default());
        }
    }
}
