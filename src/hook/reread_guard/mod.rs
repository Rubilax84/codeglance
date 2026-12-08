//! `PreToolUse`: a read of a file this context read already, unchanged
//! since, is refused, and the refusal names the read that holds it. Agents
//! print the same file again with `cat`, `sed -n` or Read and pay for its
//! lines twice.
//!
//! `PostToolUse` of a read shown whole keeps the file, the lines and the
//! file's size and modification time, per context: the session's own and
//! each subagent's apart, as `agent_id` tells them. A compaction or a
//! `/clear` drops the context's reads: what they printed is gone from it.
//!
//! It only ever refuses or stays silent: a call that does more than read,
//! a file outside a repository or ignored by git, a range not wholly read
//! before, a changed file, all run as asked. A refused call made again
//! runs, so an output lost or cut short never blocks an agent.

mod judge;
mod record;
mod recorder;
mod store;

#[cfg(test)]
mod tests;

use super::board_memory::Memory;
use super::hatch::Hatch;
use super::read_guard::{Outlined, git_ignores, only_file_reads, repository_of};
use judge::covering;
use serde_json::Value;
use std::path::PathBuf;

pub(super) use record::{Record, Stamp};
pub(super) use recorder::bash_whole;
pub(super) use store::Store;

/// The `SessionStart` sources after which the context holds no reads.
const EMPTIED_SOURCES: &[&str] = &["compact", "clear"];

/// Where the call refused last is kept.
const REFUSED_FILE: &str = "reread-refused";

pub struct RereadGuard {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
}

impl RereadGuard {
    pub fn new(sessions: PathBuf) -> Self {
        RereadGuard { sessions }
    }

    /// Why the call of this `PreToolUse` event should not run, or `None`
    /// to let it run. Another tool costs a comparison of its name, in
    /// `only_file_reads`.
    pub fn refusal(&self, event: &Value) -> Option<String> {
        let asked: Vec<Record> = only_file_reads(event)?
            .iter()
            .map(Record::of)
            .collect::<Option<_>>()?;
        let memory = self.memory(event)?;
        let kept = Store::new(&memory).records();
        let held: Vec<&Record> = asked
            .iter()
            .map(|read| covering(&kept, read))
            .collect::<Option<_>>()?;
        if held.iter().any(|record| ignored(record)) {
            return None;
        }
        let hatch = Hatch::new(&memory, REFUSED_FILE);
        if hatch.take(event) {
            return None;
        }
        hatch.open(event);
        Some(message(&asked, &held))
    }

    /// Keeps the reads a `PostToolUse` event showed whole.
    pub fn record(&self, event: &Value) {
        let shown = recorder::shown(event);
        if shown.is_empty() {
            return;
        }
        if let Some(memory) = self.memory(event) {
            Store::new(&memory).add(&shown);
        }
    }

    /// Drops the context's reads after `PostCompact`.
    pub fn forget(&self, event: &Value) {
        if let Some(memory) = self.memory(event) {
            Store::new(&memory).clear();
            Hatch::new(&memory, REFUSED_FILE).clear();
            // The outlines left the context with the reads.
            Outlined::new(&memory).forget();
        }
    }

    /// Drops them on a `SessionStart` after a compaction or a `/clear`.
    pub fn forget_at_start(&self, event: &Value) {
        if EMPTIED_SOURCES.contains(&event["source"].as_str().unwrap_or_default()) {
            self.forget(event);
        }
    }

    /// The folder of the context of `event`; none without an absolute
    /// sessions folder.
    fn memory(&self, event: &Value) -> Option<Memory> {
        self.sessions
            .is_absolute()
            .then(|| Memory::of(&self.sessions, event))?
    }
}

/// Whether git ignores the file of `record`, which map_file refuses too.
fn ignored(record: &Record) -> bool {
    repository_of(&record.path)
        .and_then(|root| Some((root, record.path.strip_prefix(root).ok()?.to_str()?)))
        .is_none_or(|(root, relative)| git_ignores(root, relative))
}

/// `Already read: src/a.rs lines 10-40, in the earlier read of the whole file, …`
fn message(asked: &[Record], held: &[&Record]) -> String {
    let reads: Vec<String> = asked
        .iter()
        .zip(held)
        .map(|(asked, held)| {
            format!(
                "{} {}, in the earlier read of {}",
                name_of(asked),
                asked.describe(),
                held.describe()
            )
        })
        .collect();
    format!(
        "Already read in this context, and unchanged since (same size and modification \
         time): {}. Use that output. If it was lost or cut short, make this same call \
         again and it runs.",
        reads.join("; ")
    )
}

/// The file from its repository's top level.
fn name_of(record: &Record) -> String {
    repository_of(&record.path)
        .and_then(|root| record.path.strip_prefix(root).ok())
        .unwrap_or(&record.path)
        .display()
        .to_string()
}
