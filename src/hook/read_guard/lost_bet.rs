//! A refusal is a bet that the outline and a range will do instead of the
//! whole file. When the agent, refused a file, came back for a range of it
//! and then asks for the file whole all the same, the bet was lost on that
//! file: its whole reads run from then on, in that context, rather than
//! being refused again. Kept apart from the outlines shown, which a change
//! of the file voids: the bet is lost on the file, whatever it holds now.
//!
//! Per context, as `Memory` tells them apart: the files refused and the
//! files lost, canonical paths a line, the last `KEPT` of each.

use crate::hook::board_memory::Memory;
use std::path::{Path, PathBuf};

/// The files the context was refused a whole read of.
const REFUSED_FILE: &str = "bet-refused";
/// The files it came back to for a range after that.
const LOST_FILE: &str = "bet-lost";
/// The most files kept in each: an older one is dropped.
pub const KEPT: usize = 256;

pub struct LostBets<'a> {
    memory: &'a Memory,
}

impl<'a> LostBets<'a> {
    pub fn new(memory: &'a Memory) -> Self {
        LostBets { memory }
    }

    /// Keeps `files` as refused whole.
    pub fn refused<'p>(&self, files: impl IntoIterator<Item = &'p Path>) {
        add(self.memory, REFUSED_FILE, files);
    }

    /// The agent reads `files` by a range: those it was refused whole
    /// before are lost bets. Nothing is read without a range among them.
    pub fn ranged<'p>(&self, files: impl IntoIterator<Item = &'p Path>) {
        let files: Vec<&Path> = files.into_iter().collect();
        if files.is_empty() {
            return;
        }
        let refused = lines(self.memory, REFUSED_FILE);
        let lost = files
            .into_iter()
            .filter(|file| refused.iter().any(|kept| kept == file));
        add(self.memory, LOST_FILE, lost);
    }

    /// Whether the bet on `file` (canonical) was lost: its whole read runs.
    pub fn lost(&self, file: &Path) -> bool {
        lines(self.memory, LOST_FILE)
            .iter()
            .any(|kept| kept == file)
    }
}

/// The paths kept in `name`, oldest first.
fn lines(memory: &Memory, name: &str) -> Vec<PathBuf> {
    memory
        .read(name)
        .unwrap_or_default()
        .lines()
        .map(PathBuf::from)
        .collect()
}

/// Adds `files` to `name`, each once, the newest last, the last `KEPT`;
/// a path a line cannot hold is left out.
fn add<'p>(memory: &Memory, name: &str, files: impl IntoIterator<Item = &'p Path>) {
    let added: Vec<&Path> = files
        .into_iter()
        .filter(|file| file.to_str().is_some_and(|path| !path.contains('\n')))
        .collect();
    if added.is_empty() {
        return;
    }
    let mut kept: Vec<PathBuf> = lines(memory, name)
        .into_iter()
        .filter(|old| !added.contains(&old.as_path()))
        .collect();
    kept.extend(added.iter().map(|file| file.to_path_buf()));
    let dropped = kept.len().saturating_sub(KEPT);
    let text: String = kept[dropped..]
        .iter()
        .filter_map(|file| Some(format!("{}\n", file.to_str()?)))
        .collect();
    memory.write(name, &text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn memory_of(home: &Path, agent: Option<&str>) -> Memory {
        let mut event = json!({"transcript_path": home.join("p/s.jsonl")});
        if let Some(agent) = agent {
            event["agent_id"] = json!(agent);
        }
        Memory::of(&home.join("sessions"), &event).unwrap()
    }

    #[test]
    fn a_range_after_a_refusal_loses_the_bet_and_nothing_else_does() {
        let home = tempfile::tempdir().unwrap();
        let memory = memory_of(home.path(), None);
        let bets = LostBets::new(&memory);
        let (a, b) = (Path::new("/r/a.ts"), Path::new("/r/b.ts"));
        bets.ranged([a]);
        assert!(!bets.lost(a), "a range of a file never refused");
        bets.refused([a, b]);
        assert!(!bets.lost(a), "refused, not yet come back");
        bets.ranged([a]);
        assert!(bets.lost(a));
        assert!(!bets.lost(b), "only the file read by a range");
        let other = memory_of(home.path(), Some("a1b2"));
        assert!(!LostBets::new(&other).lost(a), "a subagent bets apart");
    }

    #[test]
    fn past_the_cap_the_oldest_file_is_forgotten_and_a_path_with_a_newline_is_never_kept() {
        let home = tempfile::tempdir().unwrap();
        let memory = memory_of(home.path(), None);
        let bets = LostBets::new(&memory);
        let files: Vec<PathBuf> = (0..=KEPT).map(|n| format!("/r/{n}.ts").into()).collect();
        bets.refused(files.iter().map(PathBuf::as_path));
        bets.ranged(files.iter().map(PathBuf::as_path));
        assert!(!bets.lost(&files[0]), "the oldest went");
        assert!(bets.lost(&files[1]) && bets.lost(&files[KEPT]));
        let odd = Path::new("/r/a\nb.ts");
        bets.refused([odd]);
        bets.ranged([odd]);
        assert!(!bets.lost(odd));
        assert!(!bets.lost(Path::new("/r/a")), "no half of it either");
    }
}
