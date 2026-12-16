//! How often a context is told about one repository outside its reach: the
//! first time at once, then once in `EVERY` qualifying calls. A hint stays
//! in the context for every later response, and what it names costs a
//! reader far less than the long files it is given for, so ten calls
//! between two is rare enough not to nag and often enough for an agent
//! deep in a sibling repository. Per context and repository, one small
//! file: the calls since the last hint, then the repository, a line each.

use crate::hook::board_memory::Memory;
use std::path::Path;

const FILE: &str = "outside-hints";
/// Calls about one repository between two hints.
pub const EVERY: usize = 10;
/// The most repositories kept: an older one is told again.
const KEPT: usize = 16;

pub struct Throttle<'a> {
    memory: &'a Memory,
}

impl<'a> Throttle<'a> {
    pub fn new(memory: &'a Memory) -> Self {
        Throttle { memory }
    }

    /// Counts a call about `root`; whether it is the one to hint.
    pub fn allows(&self, root: &Path) -> bool {
        let root = root.to_string_lossy();
        let mut kept = self.kept();
        let at = kept.iter().position(|(_, name)| *name == root);
        let quiet = at.map(|at| kept.remove(at).0);
        let hint = quiet.is_none_or(|quiet| quiet + 1 >= EVERY);
        kept.push((
            if hint {
                0
            } else {
                quiet.unwrap_or_default() + 1
            },
            root.into_owned(),
        ));
        let from = kept.len().saturating_sub(KEPT);
        let text: Vec<String> = kept[from..]
            .iter()
            .map(|(quiet, name)| format!("{quiet}\t{name}"))
            .collect();
        self.memory.write(FILE, &text.join("\n"));
        hint
    }

    fn kept(&self) -> Vec<(usize, String)> {
        self.memory
            .read(FILE)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (quiet, name) = line.split_once('\t')?;
                Some((quiet.parse().ok()?, name.to_owned()))
            })
            .collect()
    }
}
