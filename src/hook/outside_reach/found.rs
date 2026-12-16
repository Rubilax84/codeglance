//! What a call does in a repository outside the session's reach that is
//! worth a hint: a whole read of a long source file, or a grep for one
//! definition. Only what the guards already judge is judged here: the same
//! reads, the same thresholds, the same patterns; the repository's files
//! are counted for their lines and never parsed.

use super::search::search;
use crate::hook::read_guard::{LONG_FILE_LINES, SourceRead, file_reads, repository_of};
use crate::hook::{BASH_TOOL, home};
use crate::outline::Outliners;
use crate::roots::Reach;
use crate::shown::echoed;
use crate::shown_path::shown_path;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// A long source file read whole, from the repository's top level.
    LongFile { root: PathBuf, relative: String },
    /// A grep for the definition of one name.
    Definition { root: PathBuf, name: String },
}

impl Found {
    /// The first thing `event`'s call does outside `reach`.
    pub fn of(event: &Value, outliners: &Outliners, reach: &Reach) -> Option<Found> {
        long_file(event, outliners, reach).or_else(|| definition(event, reach))
    }

    pub fn root(&self) -> &Path {
        match self {
            Found::LongFile { root, .. } | Found::Definition { root, .. } => root,
        }
    }

    /// The one line: what was found, and the command that answers it.
    pub fn hint(&self) -> String {
        let home = home();
        let place = shown_path(self.root(), home.as_deref());
        let repo = format!("--repo {place}");
        match self {
            Found::LongFile { relative, .. } => format!(
                "long file in {place}: codeglance file {} {repo}, then read the range you need",
                echoed(relative)
            ),
            Found::Definition { name, .. } => format!(
                "definition grep in {place}: codeglance find {} {repo} prints where it is",
                echoed(name)
            ),
        }
    }
}

fn long_file(event: &Value, outliners: &Outliners, reach: &Reach) -> Option<Found> {
    file_reads(event).iter().find_map(|read| {
        let read = SourceRead::of(outliners, read)?;
        let long = read.takes_most() && read.lines > LONG_FILE_LINES;
        let root = repository_of(&read.file).filter(|root| !reach.holds(root))?;
        long.then(|| Found::LongFile {
            root: root.to_path_buf(),
            relative: read.relative.clone(),
        })
    })
}

fn definition(event: &Value, reach: &Reach) -> Option<Found> {
    if event["tool_name"].as_str() != Some(BASH_TOOL) {
        return None;
    }
    let cwd = Path::new(event["cwd"].as_str()?);
    let search = search(event["tool_input"]["command"].as_str()?, home().as_deref())?;
    let root = search.paths.iter().find_map(|path| {
        let target = cwd.join(&search.dir).join(path).canonicalize().ok()?;
        let root = repository_of(&target)?;
        (!reach.holds(root)).then(|| root.to_path_buf())
    })?;
    Some(Found::Definition {
        root,
        name: search.wanted.name,
    })
}
