//! The long files a context works on, whose whole read runs: refusing it
//! only costs a round trip, since the agent reads the file to edit it
//! (or to check its edit) and makes the call again. A file is in hand
//! when the context's transcript shows it changed it (`Edited`), or when
//! its session (or its own name) holds an open claim on it on the board.
//!
//! The cost, paid only when a long file is about to be refused: the
//! transcript from where the last look stopped, and one read of the board
//! of each repository the refused files are in.

use super::edited::Edited;
use super::message::name_of;
use super::source::{SourceRead, repository_of};
use crate::board::{Entry, in_file};
use crate::hook::board_memory::Memory;
use crate::hook::own_claims::{Own, open_on};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The boards, and the time their claims are judged at.
pub struct Boards {
    pub dir: PathBuf,
    pub now: u64,
}

pub struct InHand<'a> {
    pub memory: &'a Memory,
    pub event: &'a Value,
    pub boards: Option<&'a Boards>,
    /// The folder of repositories the session works in, whose board names
    /// a file from there.
    pub folder: Option<&'a Path>,
}

impl InHand<'_> {
    /// The reads of `reads` whose file the context does not work on.
    pub fn others<'r>(&self, reads: Vec<&'r SourceRead>) -> Vec<&'r SourceRead> {
        if reads.is_empty() {
            return reads;
        }
        let edited = Edited::of(self.memory, self.event);
        let reads: Vec<&SourceRead> = reads
            .into_iter()
            .filter(|read| !edited.has(&read.file))
            .collect();
        let Some(boards) = self.boards.filter(|_| !reads.is_empty()) else {
            return reads;
        };
        let own = Own::of(self.memory, self.event);
        let mut claims: BTreeMap<PathBuf, Vec<Entry>> = BTreeMap::new();
        reads
            .into_iter()
            .filter(|read| {
                let Some(root) = self.folder.or_else(|| repository_of(&read.file)) else {
                    return true;
                };
                let held = claims.entry(root.to_path_buf()).or_insert_with(|| {
                    open_on(&boards.dir, root, boards.now)
                        .into_iter()
                        .filter(|claim| own.holds(claim))
                        .collect()
                });
                let name = name_of(read, self.folder);
                !held.iter().any(|claim| in_file(claim, &name))
            })
            .collect()
    }
}
