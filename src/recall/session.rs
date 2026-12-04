//! One transcript read for a search across a project's sessions.

use super::{indexed, session_name};
use crate::transcript::{self, Entry};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// One transcript's entries, as a search across sessions holds them.
pub struct Session {
    pub path: PathBuf,
    pub name: String,
    pub entries: Vec<Entry>,
}

impl Session {
    /// The transcript at `path`, each entry cut to what is searched: ten
    /// sessions of whole tool results would be gigabytes.
    pub fn read(path: &Path) -> Result<Session> {
        let path = transcript::allowed(path)?;
        let mut entries = transcript::entries(&std::fs::read_to_string(&path)?);
        for entry in &mut entries {
            entry.text.truncate(indexed(&entry.text).len());
        }
        Ok(Session {
            name: session_name(&path),
            path,
            entries,
        })
    }

    /// The start of its name, as a list of hits shows it.
    pub fn short_name(&self) -> String {
        super::short_name(&self.name)
    }
}
