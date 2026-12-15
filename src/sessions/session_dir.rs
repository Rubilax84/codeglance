//! The folder each session keeps its own files in, under the sessions
//! folder: named so no session can leave it, and readable by its owner
//! only, since what is kept there comes from a transcript.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[cfg(unix)]
const PRIVATE_DIR_MODE: u32 = 0o700;
#[cfg(unix)]
pub use crate::atomic::PRIVATE_FILE_MODE;
/// What older versions kept in a session's folder and nothing reads now:
/// the entries' vectors, from when the model ranked transcripts too.
const OLDER_EXTENSIONS: &[&str] = &["vec"];
/// What `codeglance recall` kept in a session's folder until it moved to
/// `envai recall` (each session's words, and the compaction summary on its
/// way between two hooks), and the count of the hints after a grep for a
/// definition, removed in #6. Named whole, not by extension: `txt` is no
/// one's alone.
const OLDER_FILES: &[&str] = &["terms.cgs", "terms.tmp", "summary.txt", "grep-hints"];

/// `<sessions>/<session>`, the name made plain.
pub fn of(sessions: &Path, session: &str) -> PathBuf {
    sessions.join(plain(session))
}

/// Only letters, digits, `-` and `_`, so no name can leave the folder.
pub fn plain(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                true => c,
                false => '_',
            },
        )
        .collect();
    match kept.is_empty() {
        true => "_".to_owned(),
        false => kept,
    }
}

pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, PRIVATE_DIR_MODE);
    builder.create(dir)
}

/// Removes the folders of sessions not written for `age`; returns how many
/// went.
pub fn prune(sessions: &Path, age: Duration) -> usize {
    let Some(cutoff) = SystemTime::now().checked_sub(age) else {
        return 0;
    };
    folders(sessions)
        .filter(|dir| last_written(dir).is_some_and(|written| written < cutoff))
        .filter(|dir| fs::remove_dir_all(dir).is_ok())
        .count()
}

/// The most the sessions' folders may hold together: past it the folders
/// written longest ago go first, however young. A session's words are a
/// few hundred kilobytes, so this is thousands of sessions.
pub const SESSIONS_CAP: u64 = 1 << 30;

/// What the sessions' folders are kept to, when a server starts and after
/// a compaction: none older than `SESSIONS_KEPT`, nothing older versions
/// left, and all of them within `SESSIONS_CAP`.
pub fn tidy(sessions: &Path) {
    prune(sessions, super::SESSIONS_KEPT);
    drop_older_formats(sessions);
    trim(sessions, SESSIONS_CAP);
}

/// Removes the folders written longest ago until all of them together
/// hold at most `cap` bytes; returns how many went.
pub fn trim(sessions: &Path, cap: u64) -> usize {
    let mut found: Vec<(Option<SystemTime>, u64, PathBuf)> = folders(sessions)
        .map(|dir| (last_written(&dir), size(&dir), dir))
        .collect();
    let mut total: u64 = found.iter().map(|(_, size, _)| size).sum();
    found.sort_by_key(|(written, _, _)| *written);
    let mut removed = 0;
    for (_, size, dir) in found {
        if total <= cap {
            break;
        }
        if fs::remove_dir_all(&dir).is_ok() {
            total = total.saturating_sub(size);
            removed += 1;
        }
    }
    removed
}

/// The bytes of a session folder's files.
fn size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flat_map(|files| files.flatten())
        .filter_map(|file| file.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

/// Removes the files older versions kept in each session's folder;
/// returns how many went.
pub fn drop_older_formats(sessions: &Path) -> usize {
    folders(sessions)
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flat_map(|files| files.flatten().map(|file| file.path()))
        .filter(|file| is_older_format(file))
        .filter(|file| fs::remove_file(file).is_ok())
        .count()
}

fn is_older_format(file: &Path) -> bool {
    let name = file.file_name().and_then(|name| name.to_str());
    let extension = file.extension().and_then(|extension| extension.to_str());
    name.is_some_and(|name| OLDER_FILES.contains(&name))
        || extension.is_some_and(|extension| OLDER_EXTENSIONS.contains(&extension))
}

/// The sessions' folders, never a link: what is removed in them stays under
/// `sessions`.
fn folders(sessions: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(sessions)
        .into_iter()
        .flat_map(|dirs| dirs.flatten())
        .filter(|dir| dir.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|dir| dir.path())
}

/// The newest of a session folder and its files: appending to a file does
/// not touch the folder's own time.
fn last_written(dir: &Path) -> Option<SystemTime> {
    let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let files = fs::read_dir(dir).ok()?.flatten().map(|file| file.path());
    std::iter::once(dir.to_path_buf())
        .chain(files)
        .filter_map(|path| modified(&path))
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_leaves_the_sessions_folder() {
        let sessions = Path::new("/sessions");
        assert_eq!(of(sessions, "../../etc"), sessions.join("______etc"));
        assert_eq!(of(sessions, ""), sessions.join("_"));
        assert_eq!(of(sessions, "5e551on-a_b"), sessions.join("5e551on-a_b"));
    }

    #[test]
    fn tidy_removes_the_files_older_versions_kept_and_nothing_else() {
        let home = tempfile::tempdir().unwrap();
        let session = home.path().join("s1");
        fs::create_dir_all(&session).unwrap();
        let old = [
            "terms.cgs",
            "terms.tmp",
            "summary.txt",
            "grep-hints",
            "entries.vec",
        ];
        let kept = ["board.jsonl", "notes.txt", "records", "terms.cgs.bak"];
        for name in old.iter().chain(&kept) {
            fs::write(session.join(name), "x").unwrap();
        }
        tidy(home.path());
        for name in old {
            assert!(!session.join(name).exists(), "{name} stays");
        }
        for name in kept {
            assert!(session.join(name).exists(), "{name} went");
        }
    }
}
