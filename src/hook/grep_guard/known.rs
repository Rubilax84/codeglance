//! The repositories one refused grep is answered from, each scanned once
//! however many names and paths the grep has: a scan asks git for every
//! file, and a grep of three paths for two names would otherwise ask six
//! times. Finding the repository of a path only looks at the disk.

use crate::repo::git::HOOK_LIMIT;
use crate::repo::{Repo, Root};
use crate::tools::Tools;
use std::path::Path;

/// A repository as one hook call has scanned it.
pub struct Scanned {
    pub root: Root,
    pub tools: Tools,
    pub repo: Repo,
}

#[derive(Default)]
pub struct Known {
    scanned: Vec<Scanned>,
}

impl Known {
    /// The repository `dir` is in, scanned the first time it is asked
    /// for; `None` where no repository is read.
    pub fn at(&mut self, dir: &Path) -> Option<&Scanned> {
        let root = Root::find(dir).ok()?;
        let at = match self.scanned.iter().position(|s| s.root.dir() == root.dir()) {
            Some(at) => at,
            None => {
                let tools = Tools::standard_within(&root, HOOK_LIMIT);
                let repo = tools.scan().ok()?;
                self.scanned.push(Scanned { root, tools, repo });
                self.scanned.len() - 1
            }
        };
        Some(&self.scanned[at])
    }
}
