//! Where Codex keeps its sessions: one rollout a session,
//! `<dir>/sessions/<year>/<month>/<day>/rollout-*.jsonl`, under the
//! directory `CODEX_HOME` names, else `~/.codex`. The first line of a
//! rollout (`session_meta`) names the session and the folder it ran in;
//! `stats` counts the rollouts of the project's folder, or every one of
//! the latest days. A path a rollout holds is compared, never opened.

use crate::stats::epoch_seconds;
use serde_json::Value;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

/// Moves Codex's directory, as Codex itself reads it.
pub const CODEX_ENV: &str = "CODEX_HOME";
/// Codex's directory under the home directory when no variable moves it.
pub const DEFAULT_DIR: &str = ".codex";
const SESSIONS_DIR: &str = "sessions";
const ROLLOUT_PREFIX: &str = "rollout-";
const ROLLOUT_EXTENSION: &str = "jsonl";
/// The type of a rollout's first line.
const META: &str = "session_meta";
/// The most of a first line read for the folder it names: Codex writes its
/// instructions into that line too, so it can be long, but never this long.
const META_MAX_BYTES: u64 = 1 << 20;
const SECONDS_A_DAY: i64 = 24 * 60 * 60;
/// A day folder is named by the local date its sessions began on, which
/// is up to 14 hours off UTC either way: it may hold entries of this long
/// after its UTC start.
const DAY_FOLDER_SPAN: i64 = 2 * SECONDS_A_DAY;
/// The digits of a year, a month and a day folder's names.
const DATE_DIGITS: [usize; 3] = [4, 2, 2];

/// The Codex directory read, and why that one; `None` for the default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexDir {
    pub dir: PathBuf,
    pub why: Option<&'static str>,
}

/// The directory `variable` (`CODEX_HOME`) names unless empty, else
/// `.codex` under `home`, when it is a Codex directory; `None` otherwise,
/// as when Codex never ran here.
pub fn pick(variable: Option<OsString>, home: Option<PathBuf>) -> Option<CodexDir> {
    let found = match variable.filter(|value| !value.is_empty()) {
        Some(dir) => CodexDir {
            dir: PathBuf::from(dir),
            why: Some("from CODEX_HOME"),
        },
        None => CodexDir {
            dir: home?.join(DEFAULT_DIR),
            why: None,
        },
    };
    is_codex_dir(&found.dir).then_some(found)
}

/// A Codex directory, by its layout: a `sessions/` folder in it, and not a
/// Claude Code configuration (which keeps a `sessions/` folder too).
pub fn is_codex_dir(dir: &Path) -> bool {
    !crate::transcript::is_config_dir(dir) && dir.join(SESSIONS_DIR).is_dir()
}

/// What a rollout's first line says of its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub id: String,
    pub cwd: String,
}

impl Meta {
    /// The session `event` opens, when it is a `session_meta` line.
    pub fn of(event: &Value) -> Option<Meta> {
        if event["type"] != META {
            return None;
        }
        let field = |name: &str| {
            event["payload"][name]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        };
        Some(Meta {
            id: field("id"),
            cwd: field("cwd"),
        })
    }
}

/// The rollouts of Codex's directory `dir`, newest first; with `since`
/// (seconds since 1970), only those of the day folders that may hold an
/// entry at or after it, so no other is listed or opened. No link is
/// followed, to a folder or to a rollout.
pub fn rollouts(dir: &Path, since: Option<i64>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for year in dated(&dir.join(SESSIONS_DIR), DATE_DIGITS[0]) {
        for month in dated(&year, DATE_DIGITS[1]) {
            for day in dated(&month, DATE_DIGITS[2]) {
                if since.is_none_or(|since| may_hold(&day, since)) {
                    found.extend(rollouts_in(&day));
                }
            }
        }
    }
    found.sort_by(|a, b| b.cmp(a));
    found
}

/// The first `limit` of `rollouts`, in their order, whose session ran in
/// `project`; only each one's first line is read.
pub fn of_project(rollouts: &[PathBuf], project: &Path, limit: usize) -> Vec<PathBuf> {
    let project = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
    let project = project.to_string_lossy();
    rollouts
        .iter()
        .filter(|path| first_meta(path).is_some_and(|meta| meta.cwd == project))
        .take(limit)
        .cloned()
        .collect()
}

/// The folders right in `parent` named by `digits` digits, not links.
fn dated(parent: &Path, digits: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.len() == digits && name.bytes().all(|byte| byte.is_ascii_digit())
        })
        .map(|entry| entry.path())
        .collect()
}

/// Whether the day folder `day` (`.../YYYY/MM/DD`) may hold an entry at or
/// after `since`; one whose date cannot be read is looked in.
fn may_hold(day: &Path, since: i64) -> bool {
    let parts: Vec<String> = day
        .components()
        .rev()
        .take(DATE_DIGITS.len())
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    let [day, month, year] = parts.as_slice() else {
        return true;
    };
    epoch_seconds(&format!("{year}-{month}-{day}T00:00:00Z"))
        .is_none_or(|start| start + DAY_FOLDER_SPAN > since)
}

/// The rollouts right in the day folder `day`: regular files, not links.
fn rollouts_in(day: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(day) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| is_rollout(path))
        .collect()
}

/// `rollout-*.jsonl`, by its name.
pub fn is_rollout(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    name.starts_with(ROLLOUT_PREFIX) && path.extension().is_some_and(|ext| ext == ROLLOUT_EXTENSION)
}

/// The session the first line of the rollout at `path` opens.
fn first_meta(path: &Path) -> Option<Meta> {
    let file = std::fs::File::open(path).ok()?;
    let mut line = Vec::new();
    BufReader::new(file.take(META_MAX_BYTES))
        .read_until(b'\n', &mut line)
        .ok()?;
    Meta::of(&serde_json::from_slice(&line).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A rollout of a session run in `cwd`, in the day folder `day`.
    fn rollout(root: &Path, day: &str, name: &str, cwd: &str) -> PathBuf {
        let folder = root.join(SESSIONS_DIR).join(day);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("rollout-{name}.jsonl"));
        let meta = serde_json::json!({
            "type": META,
            "timestamp": "2026-12-01T00:00:00Z",
            "payload": {"id": name, "cwd": cwd}
        });
        fs::write(&path, format!("{meta}\n")).unwrap();
        path
    }

    #[test]
    fn the_variable_wins_over_the_default_and_a_folder_without_sessions_is_none() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        assert_eq!(pick(None, Some(home.to_path_buf())), None, "no ~/.codex");
        fs::create_dir_all(home.join(".codex/sessions")).unwrap();
        assert_eq!(
            pick(None, Some(home.to_path_buf())),
            Some(CodexDir {
                dir: home.join(".codex"),
                why: None
            })
        );
        fs::create_dir_all(home.join("cx/sessions")).unwrap();
        assert_eq!(
            pick(Some(home.join("cx").into()), Some(home.to_path_buf())),
            Some(CodexDir {
                dir: home.join("cx"),
                why: Some("from CODEX_HOME")
            })
        );
        assert_eq!(
            pick(Some(OsString::new()), Some(home.to_path_buf())).map(|found| found.why),
            Some(None),
            "an empty variable is none"
        );
        assert_eq!(pick(Some(home.join("none").into()), None), None);
        assert_eq!(pick(None, None), None);
    }

    #[test]
    fn a_claude_configuration_with_its_own_sessions_folder_is_no_codex_dir() {
        let home = tempfile::tempdir().unwrap();
        let claude = home.path().join(".claude");
        fs::create_dir_all(claude.join("sessions")).unwrap();
        assert!(!is_codex_dir(&claude));
        assert!(!is_codex_dir(home.path()));
        fs::create_dir_all(home.path().join("sessions")).unwrap();
        assert!(is_codex_dir(home.path()));
    }

    #[test]
    fn only_the_day_folders_of_the_window_are_listed_newest_first() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let old = rollout(root, "2026/11/30", "old", "/w");
        let new = rollout(root, "2026/12/10", "new", "/w");
        let newer = rollout(root, "2026/12/13", "newer", "/w");
        fs::write(root.join("sessions/2026/12/13/notes.jsonl"), "{}").unwrap();
        fs::write(root.join("sessions/2026/12/13/rollout-x.txt"), "{}").unwrap();
        fs::create_dir_all(root.join("sessions/2026/12/xx")).unwrap();
        fs::write(root.join("sessions/2026/12/xx/rollout-odd.jsonl"), "{}").unwrap();
        fs::create_dir_all(root.join("sessions/202/12/01")).unwrap();
        fs::write(root.join("sessions/202/12/01/rollout-short.jsonl"), "{}").unwrap();
        assert_eq!(rollouts(root, None), [newer.clone(), new.clone(), old]);
        let dec_12 = epoch_seconds("2026-12-12T00:00:00Z").unwrap();
        assert_eq!(
            rollouts(root, Some(dec_12)),
            std::slice::from_ref(&newer),
            "the 10th's folder may hold the 11th's UTC entries, not the 12th's"
        );
        let dec_11 = epoch_seconds("2026-12-11T23:00:00Z").unwrap();
        assert_eq!(rollouts(root, Some(dec_11)), [newer, new]);
        assert_eq!(rollouts(&root.join("none"), None), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_link_to_a_folder_or_a_rollout_is_not_followed() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let real = rollout(outside.path(), "2026/12/01", "out", "/w");
        fs::create_dir_all(root.path().join("sessions/2026/12/02")).unwrap();
        std::os::unix::fs::symlink(
            &real,
            root.path().join("sessions/2026/12/02/rollout-l.jsonl"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("sessions/2026/12/01"),
            root.path().join("sessions/2026/12/01"),
        )
        .unwrap();
        assert_eq!(rollouts(root.path(), None), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_project_s_rollouts_are_those_run_in_its_folder_at_most_the_limit() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().canonicalize().unwrap().join("shop");
        fs::create_dir_all(&project).unwrap();
        let here = project.to_string_lossy().into_owned();
        let first = rollout(root.path(), "2026/12/03", "a", &here);
        let other = rollout(root.path(), "2026/12/02", "b", "/elsewhere");
        let below = rollout(root.path(), "2026/12/02", "c", &format!("{here}/src"));
        let second = rollout(root.path(), "2026/12/01", "d", &here);
        let broken = root.path().join("sessions/2026/12/01/rollout-e.jsonl");
        fs::write(&broken, "not json\n").unwrap();
        let all = [first.clone(), other, below, broken, second.clone()];
        assert_eq!(of_project(&all, &project, 10), [first.clone(), second]);
        assert_eq!(of_project(&all, &project, 1), [first]);
    }

    #[test]
    fn only_a_session_meta_line_opens_a_session() {
        let meta = serde_json::json!({"type": META, "payload": {"id": "i", "cwd": "/w"}});
        assert_eq!(
            Meta::of(&meta),
            Some(Meta {
                id: "i".into(),
                cwd: "/w".into()
            })
        );
        assert_eq!(Meta::of(&serde_json::json!({"type": "event_msg"})), None);
    }
}
