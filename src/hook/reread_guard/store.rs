//! The reads one context made, in the session's private folder (or its
//! subagent's): the last `RECORDS_CAP` of them. The same store, under
//! another file and cap, keeps the files whose outline the context saw.

use super::record::Record;
use crate::hook::board_memory::Memory;

const RECORDS_FILE: &str = "reread-records";
/// The most reads kept: an older one is dropped, so the file never grows
/// past a few dozen kilobytes.
pub const RECORDS_CAP: usize = 200;

pub struct Store<'a> {
    memory: &'a Memory,
    /// The file of the context's folder that keeps the records.
    file: &'static str,
    cap: usize,
}

impl<'a> Store<'a> {
    pub fn new(memory: &'a Memory) -> Self {
        Store::in_file(memory, RECORDS_FILE, RECORDS_CAP)
    }

    /// A store of its own: at most `cap` records, in `file`.
    pub fn in_file(memory: &'a Memory, file: &'static str, cap: usize) -> Self {
        Store { memory, file, cap }
    }

    /// Every read kept, oldest first.
    pub fn records(&self) -> Vec<Record> {
        self.memory
            .read(self.file)
            .unwrap_or_default()
            .lines()
            .filter_map(Record::from_line)
            .collect()
    }

    /// Keeps `added` after the others, dropping the oldest past the cap.
    pub fn add(&self, added: &[Record]) {
        self.keep(self.records().iter().chain(added));
    }

    /// Keeps `records` and nothing else, dropping the oldest past the cap.
    pub fn keep<'r>(&self, records: impl Iterator<Item = &'r Record>) {
        let mut lines: Vec<String> = records.filter_map(Record::to_line).collect();
        let dropped = lines.len().saturating_sub(self.cap);
        lines.drain(..dropped);
        self.memory.write(self.file, &(lines.join("\n") + "\n"));
    }

    pub fn clear(&self) {
        self.memory.forget(self.file);
    }
}
