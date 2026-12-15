//! `SubagentStart`: a subagent starts knowing the shape of the repository
//! it works in - its top directories, its projects - after the lines on
//! how to look code up (`LOOKUPS`, joined by `subagent_start`), in at most
//! `MAX_LINES` lines added to its context. A subagent starts with only its prompt; without this its first
//! calls are `ls`, `find` and greps that map the repository again.
//!
//! The repository is listed once and the words kept in a private file of
//! `dir`, named after the repository: they are listed again only when its
//! git index (or, for a folder of repositories, the folder) changed or a
//! day went by. Each start costs a look for the repository's top level
//! (one git call) and a read of that file. It never stops a start:
//! whatever fails (no repository, a list git refuses, a cache it cannot
//! write) means no orientation, or one listed again next time.

mod text;

pub use text::{LOOKUPS, MAX_LINES};

use crate::nx;
use crate::repo::Root;
use crate::repo::git::HOOK_LIMIT;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How long words listed are kept even with nothing changed, in seconds.
const KEPT_FOR: u64 = 24 * 60 * 60;
const GIT_INDEX: &str = ".git/index";
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Orientation {
    /// Where the words of each repository are kept.
    dir: PathBuf,
}

impl Orientation {
    pub fn new(dir: PathBuf) -> Self {
        Orientation { dir }
    }

    /// The orientation for a subagent starting in `event`'s directory at
    /// `now`; `None` outside every repository or when it cannot be listed.
    pub fn context(&self, event: &Value, now: SystemTime) -> Option<String> {
        let root = Root::find(Path::new(event["cwd"].as_str()?)).ok()?;
        let stamp = stamp_of(root.dir(), now)?;
        let file = self
            .dir
            .join(crate::hash::sha256(root.dir().to_string_lossy().as_bytes()));
        if let Some(kept) = std::fs::read_to_string(&file).ok()
            && let Some((kept_stamp, words)) = kept.split_once('\n')
            && kept_stamp == stamp
        {
            return Some(words.to_owned());
        }
        let words = listed(&root)?;
        if crate::sessions::session_dir::create_private_dir(&self.dir).is_ok() {
            let _ = crate::atomic::write_private(&file, format!("{stamp}\n{words}").as_bytes());
        }
        Some(words)
    }
}

/// The repository at `root`, listed now.
fn listed(root: &Root) -> Option<String> {
    let repo = root.source_within(HOOK_LIMIT).scan().ok()?;
    let paths: Vec<&str> = repo.files().map(|(path, _)| path).collect();
    let name = root.dir().file_name().map_or_else(
        || root.dir().to_string_lossy(),
        |name| name.to_string_lossy(),
    );
    Some(text::orientation(&name, &paths, nx::discover(&repo).len()))
}

/// What changes when the repository's files may have: its git index, or
/// the folder of repositories itself, and the day; and the version that
/// wrote the words, so words an older one listed are listed again.
fn stamp_of(root: &Path, now: SystemTime) -> Option<String> {
    let index = root.join(GIT_INDEX);
    let watched = match index.is_file() {
        true => index,
        false => root.to_path_buf(),
    };
    let meta = std::fs::metadata(watched).ok()?;
    let changed = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let day = now.duration_since(UNIX_EPOCH).ok()?.as_secs() / KEPT_FOR;
    Some(format!(
        "{VERSION} {}.{} {} {day}",
        changed.as_secs(),
        changed.subsec_nanos(),
        meta.len()
    ))
}

#[cfg(test)]
mod tests;
