//! The files whose outline this context was shown, so that a long file the
//! agent then reads whole (to edit it, to check it) runs instead of being
//! refused again: "outline first" is the rule, not "never whole".
//!
//! An outline is shown by a refusal of the guard that carried it, or by
//! `codeglance file` in Bash or the MCP `map_file`, which `PostToolUse`
//! records. Per context, as `Memory` tells them apart, one record to a file
//! (path, size and modification time), the last `OUTLINED_CAP` of them.
//! Together refusals judge files that are not long, which have no outline
//! to show, so being outlined does not lift them. A compaction or a
//! `/clear` forgets them: the outlines left the context.

use super::call;
use super::stamp::{Stamp, Stamped};
use crate::hook::board_memory::Memory;
use serde_json::Value;
use std::path::{Path, PathBuf};

const OUTLINED_FILE: &str = "outlined-files";
/// The most files kept: an older one is dropped.
pub const OUTLINED_CAP: usize = 256;
/// The `SessionStart` sources after which the context holds no outline.
const EMPTIED_SOURCES: &[&str] = &["compact", "clear"];

pub struct Outlined<'a> {
    memory: &'a Memory,
}

impl<'a> Outlined<'a> {
    pub fn new(memory: &'a Memory) -> Self {
        Outlined { memory }
    }

    /// Whether the outline of `file` (canonical) was shown while it was as
    /// it is now. A file changed since has a record that no longer
    /// matches, and is outlined again: the outline shown may have moved.
    pub fn has(&self, file: &Path) -> bool {
        Stamp::of(file).is_some_and(|stamp| {
            self.records()
                .iter()
                .any(|record| record.path == file && record.stamp == stamp)
        })
    }

    /// Keeps `files` (canonical) as outlined, each once, the newest last.
    pub fn add(&self, files: &[PathBuf]) {
        let added: Vec<Stamped> = files.iter().filter_map(|file| Stamped::of(file)).collect();
        if added.is_empty() {
            return;
        }
        let kept = self.records();
        let others = kept
            .iter()
            .filter(|record| added.iter().all(|new| new.path != record.path));
        let mut lines: Vec<String> = others.chain(&added).filter_map(Stamped::to_line).collect();
        let dropped = lines.len().saturating_sub(OUTLINED_CAP);
        lines.drain(..dropped);
        self.memory.write(OUTLINED_FILE, &(lines.join("\n") + "\n"));
    }

    pub fn forget(&self) {
        self.memory.forget(OUTLINED_FILE);
    }

    /// Every file kept, oldest first.
    fn records(&self) -> Vec<Stamped> {
        self.memory
            .read(OUTLINED_FILE)
            .unwrap_or_default()
            .lines()
            .filter_map(Stamped::from_line)
            .collect()
    }
}

/// Keeps the files whose outline a `PostToolUse` event showed, in the
/// context of `event`; none without an absolute sessions folder.
pub fn record(sessions: &Path, event: &Value) {
    let shown = call::outlined_files(event);
    if shown.is_empty() || !sessions.is_absolute() {
        return;
    }
    if let Some(memory) = Memory::of(sessions, event) {
        Outlined::new(&memory).add(&shown);
    }
}

/// Forgets the outlines of the context of `event`, after `PostCompact`.
pub fn forget(sessions: &Path, event: &Value) {
    if !sessions.is_absolute() {
        return;
    }
    if let Some(memory) = Memory::of(sessions, event) {
        Outlined::new(&memory).forget();
    }
}

/// Forgets them on a `SessionStart` after a compaction or a `/clear`.
pub fn forget_at_start(sessions: &Path, event: &Value) {
    if EMPTIED_SOURCES.contains(&event["source"].as_str().unwrap_or_default()) {
        forget(sessions, event);
    }
}
