//! Where the tools get the repository they answer about.
//!
//! One root is all codeglance serves today. Several repositories at once
//! (one product split over a few) will be one `RepoSource` per root, picked
//! by name in a workspace above them; the tools and the outline cache stay
//! as they are, since the cache is keyed by a blob's content, not its path.

use super::Repo;
use anyhow::Result;
use std::path::PathBuf;

pub trait RepoSource: Send + Sync {
    /// A fresh snapshot, so an edit made a second ago is seen.
    fn scan(&self) -> Result<Repo>;
}

/// The one repository whose top level is `root`.
pub struct SingleRoot {
    root: PathBuf,
}

impl SingleRoot {
    pub fn new(root: PathBuf) -> SingleRoot {
        SingleRoot { root }
    }
}

impl RepoSource for SingleRoot {
    fn scan(&self) -> Result<Repo> {
        Repo::scan(self.root.clone())
    }
}
