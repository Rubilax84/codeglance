//! Whether git tracks anything in a top-level folder as the disk names it.
//! A disk that ignores case (APFS and NTFS as they come) or the form of an
//! accent takes `.Agent-Cache` for `.agent-cache`: a repository committing
//! the one fills the other, and comparing the spellings would miss it. Two
//! names the disk takes for one folder lead to the same entry, so the
//! entries are compared, not the names.

use super::Repo;
use std::collections::HashSet;
use std::path::Path;

/// What the disk knows an entry by, its own and not a symlink's target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntryId {
    device: u64,
    inode: u64,
}

impl EntryId {
    #[cfg(unix)]
    pub fn of(path: &Path) -> Option<EntryId> {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::symlink_metadata(path).ok()?;
        Some(EntryId {
            device: meta.dev(),
            inode: meta.ino(),
        })
    }

    /// Without a way to ask, only the spelling git tracks is compared.
    #[cfg(not(unix))]
    pub fn of(_path: &Path) -> Option<EntryId> {
        None
    }
}

impl Repo {
    /// Whether git tracks anything inside `dir`, a folder at the top level,
    /// by its own spelling or by any other the disk takes for it.
    pub fn tracks_on_disk(&self, dir: &str) -> bool {
        self.tracks_under(dir)
            || EntryId::of(&self.root.join(dir)).is_some_and(|id| self.top_entries().contains(&id))
    }

    /// The entries at the top level that hold what git tracks, looked at
    /// once a scan: one look at each, whatever the repository's size.
    fn top_entries(&self) -> &HashSet<EntryId> {
        self.top_entries.get_or_init(|| {
            let tops: HashSet<&str> = self
                .files
                .keys()
                .chain(&self.unread)
                .filter_map(|path| path.split_once('/').map(|(top, _)| top))
                .collect();
            tops.into_iter()
                .filter_map(|top| EntryId::of(&self.root.join(top)))
                .collect()
        })
    }
}
