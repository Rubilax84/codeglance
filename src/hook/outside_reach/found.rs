//! What a call does in a repository outside the session's reach that is
//! worth a hint: a whole read of a long source file, or a grep for one
//! definition. Only what the guards already judge is judged here: the same
//! reads, the same thresholds, the same patterns; the repository's files
//! are counted for their lines and never parsed.

use crate::hook::read_guard::{LONG_FILE_LINES, SourceRead, file_reads, repository_of};
use crate::hook::{BASH_TOOL, home};
use crate::outline::Outliners;
use crate::roots::Reach;
use crate::shell::grep::search;
use crate::shown::echoed;
use crate::shown_path::shown_path;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// A long source file read whole, from the repository's top level.
    LongFile {
        root: PathBuf,
        /// The root as the command addressed it, for the line shown.
        addressed: PathBuf,
        relative: String,
    },
    /// A grep for the definition of one name.
    Definition {
        root: PathBuf,
        addressed: PathBuf,
        name: String,
    },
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

    /// The root as the call addressed it (a link's own path, not its
    /// target's), the real one when the two are not one repository.
    fn addressed(&self) -> &Path {
        match self {
            Found::LongFile { addressed, .. } | Found::Definition { addressed, .. } => addressed,
        }
    }

    /// The one line: what was found, and the command that answers it.
    pub fn hint(&self) -> String {
        let home = home();
        let place = shown_path(self.addressed(), home.as_deref());
        let repo = format!("--repo {}", argument(&place));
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

/// `place` as one shell word: single-quoted when it holds anything a shell
/// would split or expand, a leading `~/` left outside the quotes so it
/// still expands.
pub(super) fn argument(place: &str) -> String {
    let (tilde, rest) = match place.strip_prefix("~/") {
        Some(rest) => ("~/", rest),
        None => ("", place),
    };
    let plain = !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_alphanumeric() || "/._-+@%:,=".contains(c));
    match plain || place == "~" {
        true => place.to_owned(),
        false => format!("{tilde}'{}'", rest.replace('\'', r"'\''")),
    }
}

/// The repository root of `file` as `file` was addressed, when it is the
/// repository `root` (the real one) and not another reached through a link.
fn addressed_root(file: &Path, root: &Path) -> PathBuf {
    repository_of(file)
        .filter(|top| top.canonicalize().is_ok_and(|real| real == root))
        .unwrap_or(root)
        .to_path_buf()
}

fn long_file(event: &Value, outliners: &Outliners, reach: &Reach) -> Option<Found> {
    file_reads(event).iter().find_map(|read| {
        let addressed = read;
        let read = SourceRead::of(outliners, read)?;
        let long = read.takes_most() && read.lines > LONG_FILE_LINES;
        let root = repository_of(&read.file).filter(|root| !reach.holds(root))?;
        long.then(|| Found::LongFile {
            root: root.to_path_buf(),
            addressed: addressed_root(&addressed.path, root),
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
    let (root, addressed) = search.paths.iter().find_map(|path| {
        let given = cwd.join(&search.dir).join(path);
        let target = given.canonicalize().ok()?;
        let root = repository_of(&target)?;
        (!reach.holds(root)).then(|| (root.to_path_buf(), addressed_root(&given, root)))
    })?;
    Some(Found::Definition {
        root,
        addressed,
        name: search.wanted.name,
    })
}
