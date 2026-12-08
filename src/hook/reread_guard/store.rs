//! The reads one context made, in the session's private folder (or its
//! subagent's): the last `RECORDS_CAP` of them.

use super::record::Record;
use crate::hook::board_memory::Memory;

const RECORDS_FILE: &str = "reread-records";
/// The most reads kept: an older one is dropped, so the file never grows
/// past a few dozen kilobytes.
pub const RECORDS_CAP: usize = 200;

pub struct Store<'a> {
    memory: &'a Memory,
}

impl<'a> Store<'a> {
    pub fn new(memory: &'a Memory) -> Self {
        Store { memory }
    }

    /// Every read kept, oldest first.
    pub fn records(&self) -> Vec<Record> {
        self.memory
            .read(RECORDS_FILE)
            .unwrap_or_default()
            .lines()
            .filter_map(Record::from_line)
            .collect()
    }

    /// Keeps `added` after the others, dropping the oldest past the cap.
    pub fn add(&self, added: &[Record]) {
        let mut lines: Vec<String> = self
            .records()
            .iter()
            .chain(added)
            .filter_map(Record::to_line)
            .collect();
        let dropped = lines.len().saturating_sub(RECORDS_CAP);
        lines.drain(..dropped);
        self.memory.write(RECORDS_FILE, &(lines.join("\n") + "\n"));
    }

    pub fn clear(&self) {
        self.memory.forget(RECORDS_FILE);
    }
}
