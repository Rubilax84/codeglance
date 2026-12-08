//! The files whose outline this context was shown, so that a long file the
//! agent then reads whole (to edit it, to check it) runs instead of being
//! refused again: "outline first" is the rule, not "never whole".
//!
//! An outline is shown by a refusal of the guard that carried it, or by
//! `codeglance file` in Bash or the MCP `map_file`, which `PostToolUse`
//! records. Per context, as `Memory` tells them apart, one record to a file
//! (path, size and modification time), the last `OUTLINED_CAP` of them.
//! Together refusals judge files that are not long, which have no outline
//! to show, so being outlined does not lift them.

use super::call;
use crate::hook::board_memory::Memory;
use crate::hook::reread_guard::{Record, Stamp, Store};
use serde_json::Value;
use std::path::{Path, PathBuf};

const OUTLINED_FILE: &str = "outlined-files";
/// The most files kept: an older one is dropped.
pub const OUTLINED_CAP: usize = 256;

pub struct Outlined<'a> {
    store: Store<'a>,
}

impl<'a> Outlined<'a> {
    pub fn new(memory: &'a Memory) -> Self {
        Outlined {
            store: Store::in_file(memory, OUTLINED_FILE, OUTLINED_CAP),
        }
    }

    /// Whether the outline of `file` (canonical) was shown while it was as
    /// it is now. A file changed since has a record that no longer
    /// matches, and is outlined again: the outline shown may have moved.
    pub fn has(&self, file: &Path) -> bool {
        Stamp::of(file).is_some_and(|stamp| {
            self.store
                .records()
                .iter()
                .any(|record| record.path == file && record.stamp == stamp)
        })
    }

    /// Keeps `files` (canonical) as outlined, each once, the newest last.
    pub fn add(&self, files: &[PathBuf]) {
        let added: Vec<Record> = files.iter().filter_map(|file| record_of(file)).collect();
        if added.is_empty() {
            return;
        }
        let kept = self.store.records();
        let others = kept
            .iter()
            .filter(|record| added.iter().all(|new| new.path != record.path));
        self.store.keep(others.chain(&added));
    }

    pub fn forget(&self) {
        self.store.clear();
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

fn record_of(file: &Path) -> Option<Record> {
    Some(Record {
        path: file.to_path_buf(),
        first: 1,
        last: None,
        stamp: Stamp::of(file)?,
        opens_edit: false,
    })
}
