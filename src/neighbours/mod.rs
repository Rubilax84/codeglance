//! The other sessions of a project, as the ends of their transcripts tell:
//! what each is called, on which branch, what it was asked and said last,
//! which files it edited, and how long ago it last wrote. A session that
//! starts learns from them who works beside it, or what was done before
//! it; one that edits a file learns that another edited it a moment ago.
//!
//! They are the transcripts beside the session's own, in the folder Claude
//! Code keeps the project's sessions in under its configuration, so a
//! session of one configuration never sees another's.

mod tail;
pub mod utc;

pub use tail::{Edit, Tail, edited_path, is_edit_tool, read_tail};

use crate::sessions::project::transcripts;
use crate::transcript;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A transcript and when it was last written.
pub type Written = (SystemTime, PathBuf);

/// Another session of the project and how long it has been quiet, its
/// subagents counted: a session waiting on one writes nothing itself.
pub struct Neighbour {
    pub path: PathBuf,
    /// The transcripts of its subagents, each in its session's folder,
    /// with when each was last written.
    pub helpers: Vec<Written>,
    pub idle: Duration,
}

impl Neighbour {
    /// The start of its name, enough to tell it from the others.
    pub fn short_name(&self) -> String {
        crate::sessions::short_name(&crate::sessions::session_name(&self.path))
    }
}

/// How many of the project's latest sessions are looked at: a task that
/// runs on a schedule leaves many sessions, and only the latest few tell
/// who works now.
pub const SCANNED: usize = 25;
/// A session quiet for less than this is taken to be working now.
pub const WORKING: Duration = Duration::from_secs(15 * 60);
/// Only a session that wrote within this long is looked at for subagents:
/// one waiting on a subagent wrote when it started it.
const HELPERS_WITHIN: Duration = Duration::from_secs(24 * 60 * 60);
/// Where Claude Code keeps a session's subagents' transcripts, in the
/// folder named after the session.
const HELPERS_DIR: &str = "subagents";

/// `text` on one line, at most `limit` characters, `…` where it was cut.
pub fn short(text: &str, limit: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

const TITLE_CHARS: usize = 80;
const ASKED_CHARS: usize = 100;
const SAID_CHARS: usize = 160;

/// What a session's tail tells, one short part each, joined by ` · `:
/// `"Title" · main · asked: "…" · said: "…"`; `None` when it tells
/// nothing (a branch alone says nothing of the work).
pub fn describe(tail: &Tail) -> Option<String> {
    let quoted = |text: &Option<String>, limit| {
        text.as_deref()
            .map(|text| format!("\"{}\"", short(text, limit)))
    };
    if tail.title.is_none() && tail.asked.is_none() && tail.said.is_none() {
        return None;
    }
    let parts: Vec<String> = [
        quoted(&tail.title, TITLE_CHARS),
        tail.branch.clone(),
        quoted(&tail.asked, ASKED_CHARS).map(|text| format!("asked: {text}")),
        quoted(&tail.said, SAID_CHARS).map(|text| format!("said: {text}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    Some(parts.join(" · "))
}

/// How long ago, as a list of sessions says it: `working now` while it
/// writes, then minutes, hours, days.
pub fn ago(idle: Duration) -> String {
    let minutes = idle.as_secs() / 60;
    match idle {
        _ if idle < WORKING => "working now".to_owned(),
        _ if minutes < 60 => format!("{minutes} min ago"),
        _ if minutes < 48 * 60 => format!("{} h ago", minutes / 60),
        _ => format!("{} d ago", minutes / (24 * 60)),
    }
}

/// The sessions beside the transcript at `own`, the latest first, at most
/// `limit`; none when `own` is not a transcript's place.
pub fn beside(own: &Path, limit: usize, now: SystemTime) -> Vec<Neighbour> {
    let Some(folder) = own.parent() else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, PathBuf, Vec<Written>)> = transcripts(folder)
        .into_iter()
        .filter(|(_, path)| path.file_name() != own.file_name())
        .map(|(written, path)| with_helpers(written, path, now))
        .collect();
    found.sort_by_key(|(written, _, _)| std::cmp::Reverse(*written));
    found
        .into_iter()
        .filter(|(_, path, _)| transcript::allowed(path).is_ok())
        .take(limit)
        .map(|(written, path, helpers)| Neighbour {
            idle: now.duration_since(written).unwrap_or_default(),
            path,
            helpers,
        })
        .collect()
}

/// A session's transcript with its subagents' and when any of them was
/// last written; an older session's subagents are not looked for.
fn with_helpers(
    written: SystemTime,
    path: PathBuf,
    now: SystemTime,
) -> (SystemTime, PathBuf, Vec<Written>) {
    let recent = now.duration_since(written).unwrap_or_default() < HELPERS_WITHIN;
    let helpers = match (recent, path.file_stem()) {
        (true, Some(stem)) => transcripts(&path.with_file_name(stem).join(HELPERS_DIR)),
        _ => Vec::new(),
    };
    let newest = helpers
        .iter()
        .map(|(at, _)| *at)
        .fold(written, SystemTime::max);
    let helpers = helpers
        .into_iter()
        .filter(|(_, helper)| transcript::allowed(helper).is_ok())
        .collect();
    (newest, path, helpers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_text_is_one_short_line_and_an_age_is_said_plainly() {
        assert_eq!(short("a  b\n\tc", 10), "a b c");
        assert_eq!(short("abcdef", 3), "abc…");
        assert_eq!(short("абвгд", 4), "абвг…");
        assert_eq!(short("abc", 3), "abc");
        let minutes = |m: u64| ago(Duration::from_secs(m * 60));
        assert_eq!(minutes(0), "working now");
        assert_eq!(minutes(14), "working now");
        assert_eq!(minutes(15), "15 min ago");
        assert_eq!(minutes(59), "59 min ago");
        assert_eq!(minutes(60), "1 h ago");
        assert_eq!(minutes(47 * 60 + 59), "47 h ago");
        assert_eq!(minutes(48 * 60), "2 d ago");
    }

    #[test]
    fn a_session_is_described_by_what_its_tail_tells_cut_short() {
        let full = Tail {
            title: Some("Paint tool".into()),
            branch: Some("feat/7".into()),
            asked: Some("ask ".repeat(60)),
            said: Some("Brush\n done.".into()),
            edits: Vec::new(),
        };
        assert_eq!(
            describe(&full).unwrap(),
            format!(
                "\"Paint tool\" · feat/7 · asked: \"{}…\" · said: \"Brush done.\"",
                &"ask ".repeat(60)[..ASKED_CHARS]
            )
        );
        let said_only = Tail {
            branch: Some("main".into()),
            said: Some("s".repeat(SAID_CHARS + 1)),
            ..Tail::default()
        };
        assert_eq!(
            describe(&said_only).unwrap(),
            format!("main · said: \"{}…\"", "s".repeat(SAID_CHARS))
        );
        let titled = Tail {
            title: Some("t".repeat(TITLE_CHARS + 1)),
            ..Tail::default()
        };
        assert_eq!(
            describe(&titled).unwrap(),
            format!("\"{}…\"", "t".repeat(TITLE_CHARS))
        );
        let asked = Tail {
            asked: Some("go".into()),
            ..Tail::default()
        };
        assert_eq!(describe(&asked).unwrap(), "asked: \"go\"");
        let branch_only = Tail {
            branch: Some("main".into()),
            ..Tail::default()
        };
        assert_eq!(describe(&branch_only), None);
    }

    #[test]
    fn the_sessions_beside_one_are_the_others_in_its_folder_latest_first() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".claude/projects/-repo");
        fs::create_dir_all(folder.join("own/subagents")).unwrap();
        for name in ["own", "older", "newer"] {
            fs::write(folder.join(format!("{name}.jsonl")), "{}\n").unwrap();
        }
        fs::write(folder.join("own/subagents/agent.jsonl"), "{}\n").unwrap();
        fs::write(folder.join("notes.txt"), "").unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(folder.join("older.jsonl"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        let now = SystemTime::now() + Duration::from_secs(1);
        let found = beside(&folder.join("own.jsonl"), 10, now);
        let names: Vec<String> = found.iter().map(Neighbour::short_name).collect();
        assert_eq!(names, ["newer", "older"]);
        assert!(found[1].idle >= Duration::from_secs(3600));
        assert!(found[0].idle < Duration::from_secs(60));
        assert_eq!(beside(&folder.join("own.jsonl"), 1, now).len(), 1);
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("a.jsonl"), "{}\n").unwrap();
        assert!(beside(&elsewhere.path().join("b.jsonl"), 10, now).is_empty());
        assert!(beside(Path::new(""), 10, now).is_empty());
    }
}
