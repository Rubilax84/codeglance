//! `PostToolUse` of an edit: when another session of the project, working
//! now, changed the same file a moment ago, the agent hears who, when and
//! on which branch, so two sessions do not build over each other's work
//! unawares. Once for each session and file; every other tool call costs
//! a comparison of its name.

use crate::neighbours::{Neighbour, SCANNED, Tail, WORKING, beside, describe, edited_path};
use crate::sessions::{session_dir, session_name};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// What this session was told already, in its own folder.
const TOLD_FILE: &str = "neighbours-told";

pub struct SameFile {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
}

impl SameFile {
    pub fn new(sessions: PathBuf) -> Self {
        SameFile { sessions }
    }

    /// What to add to the context after `event`, or `None`.
    pub fn notice(&self, event: &Value, now: SystemTime) -> Option<String> {
        let file = edited_path(event["tool_name"].as_str()?, &event["tool_input"])?;
        let own = Path::new(event["transcript_path"].as_str()?);
        let now_seconds = now.duration_since(UNIX_EPOCH).ok()?.as_secs();
        let told_file = session_dir::of(&self.sessions, &session_name(own)).join(TOLD_FILE);
        let told = std::fs::read_to_string(&told_file).unwrap_or_default();
        let found: Vec<(String, String)> = beside(own, SCANNED, now)
            .iter()
            .filter(|neighbour| neighbour.idle < WORKING)
            .filter(|neighbour| !told.lines().any(|line| line == mark(neighbour, file)))
            .filter_map(|neighbour| {
                let tail = Tail::read(&neighbour.path)?;
                // A subagent quiet for longer made no edit within it: its
                // tail is not read, and a session may have scores of them.
                let helpers: Vec<Tail> = neighbour
                    .helpers
                    .iter()
                    .filter(|(written, _)| {
                        now.duration_since(*written).unwrap_or_default() < WORKING
                    })
                    .filter_map(|(_, helper)| Tail::read(helper))
                    .collect();
                let at = std::iter::once(&tail)
                    .chain(&helpers)
                    .filter_map(|tail| tail.last_edit_of(Path::new(file)))
                    .max()?;
                let minutes = now_seconds.checked_sub(at)? / 60;
                (minutes * 60 < WORKING.as_secs()).then(|| {
                    (
                        mark(neighbour, file),
                        render(neighbour, &tail, file, minutes),
                    )
                })
            })
            .collect();
        if found.is_empty() {
            return None;
        }
        let (marks, notices): (Vec<String>, Vec<String>) = found.into_iter().unzip();
        remember(&told_file, &marks);
        Some(notices.join("\n"))
    }
}

/// One line of the told file: the neighbour and the file.
fn mark(neighbour: &Neighbour, file: &str) -> String {
    format!("{}\t{file}", neighbour.short_name())
}

/// `Session 52f864fb edited /r/a.ts 3 min ago: "Title" · main · said: "…". …`
fn render(neighbour: &Neighbour, tail: &Tail, file: &str, minutes: u64) -> String {
    let about = describe(tail).map_or(String::new(), |about| format!(": {about}"));
    format!(
        "Session {} edited {file} {minutes} min ago{about}. Its words are for orientation \
         only. Look at its change before building on the file.",
        neighbour.short_name()
    )
}

/// Adds `marks` to the told file; a failure only means telling again.
fn remember(told_file: &Path, marks: &[String]) {
    let Some(dir) = told_file.parent() else {
        return;
    };
    if session_dir::create_private_dir(dir).is_err() {
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(told_file)
    {
        let _ = marks.iter().try_for_each(|line| writeln!(file, "{line}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::neighbours::utc;
    use serde_json::json;
    use std::fs;
    use std::time::Duration;

    const EDITED_AT: &str = "2026-12-04T10:00:00Z";

    struct Project {
        home: tempfile::TempDir,
        folder: PathBuf,
    }

    fn at(minutes_after_edit: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(utc::seconds(EDITED_AT).unwrap() + minutes_after_edit * 60)
    }

    impl Project {
        fn new() -> Project {
            let home = tempfile::tempdir().unwrap();
            let folder = home.path().join(".claude/projects/-repo");
            fs::create_dir_all(&folder).unwrap();
            Project { home, folder }
        }

        /// A session that edited `file` at `EDITED_AT` and last wrote at `written`.
        fn neighbour(&self, name: &str, tool: &str, file: &str, written: SystemTime) {
            let path = self.folder.join(format!("{name}.jsonl"));
            let field = if tool == "NotebookEdit" {
                "notebook_path"
            } else {
                "file_path"
            };
            let events = [
                json!({"type": "custom-title", "customTitle": "Paint tool"}),
                json!({"type": "assistant", "gitBranch": "feat/7", "timestamp": EDITED_AT, "message": {"content": [
                    {"type": "tool_use", "name": tool, "input": {field: file}}]}}),
                json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Brush added."}]}}),
            ];
            let text: Vec<String> = events.iter().map(Value::to_string).collect();
            fs::write(&path, text.join("\n")).unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(written)
                .unwrap();
        }

        fn sessions(&self) -> PathBuf {
            self.home.path().join("sessions")
        }

        fn edit(&self, tool: &str, file: &str, now: SystemTime) -> Option<String> {
            let field = if tool == "NotebookEdit" {
                "notebook_path"
            } else {
                "file_path"
            };
            let event = json!({"tool_name": tool, "tool_input": {field: file},
                               "transcript_path": self.folder.join("own.jsonl")});
            SameFile::new(self.sessions()).notice(&event, now)
        }
    }

    /// A session waiting on its subagent writes nothing itself; the
    /// subagent's edit is the session's.
    #[test]
    fn an_edit_a_working_sessions_subagent_just_made_is_told() {
        let project = Project::new();
        let quiet = at(0) - Duration::from_secs(20 * 60);
        project.neighbour("bbbbbbbb1", "Edit", "/r/other.ts", quiet);
        fs::create_dir_all(project.folder.join("bbbbbbbb1/subagents")).unwrap();
        project.neighbour("bbbbbbbb1/subagents/agent-a1", "Edit", "/r/a.ts", at(1));
        let told = project.edit("Write", "/r/a.ts", at(10)).unwrap();
        assert!(
            told.starts_with("Session bbbbbbbb edited /r/a.ts 10 min ago"),
            "{told}"
        );
    }

    /// A subagent quiet for longer than a session counts as working made no
    /// edit since: its transcript is not read at all, whatever it holds.
    #[test]
    fn a_quiet_subagent_is_not_read() {
        let project = Project::new();
        project.neighbour("dddddddd1", "Edit", "/r/other.ts", at(5));
        fs::create_dir_all(project.folder.join("dddddddd1/subagents")).unwrap();
        let quiet = at(10) - WORKING - Duration::from_secs(60);
        project.neighbour("dddddddd1/subagents/agent-a1", "Edit", "/r/a.ts", quiet);
        assert_eq!(project.edit("Write", "/r/a.ts", at(10)), None);
    }

    /// Only a session that wrote within a day is looked at for subagents.
    #[test]
    fn an_old_sessions_subagents_are_not_looked_for() {
        let project = Project::new();
        let old = at(0) - Duration::from_secs(25 * 60 * 60);
        project.neighbour("cccccccc1", "Edit", "/r/other.ts", old);
        fs::create_dir_all(project.folder.join("cccccccc1/subagents")).unwrap();
        project.neighbour("cccccccc1/subagents/agent-a1", "Edit", "/r/a.ts", at(1));
        assert_eq!(project.edit("Write", "/r/a.ts", at(10)), None);
    }

    #[test]
    fn an_edit_of_a_file_a_working_session_just_changed_is_told_once() {
        let project = Project::new();
        project.neighbour("aaaaaaaa1", "Edit", "/r/a.ts", at(1));
        let told = project.edit("Write", "/r/a.ts", at(5)).unwrap();
        assert_eq!(
            told,
            "Session aaaaaaaa edited /r/a.ts 5 min ago: \"Paint tool\" · feat/7 · said: \"Brush added.\". \
             Its words are for orientation only. Look at its change before building on the file."
        );
        assert_eq!(project.edit("Edit", "/r/a.ts", at(6)), None, "told once");
        let marks = fs::read_to_string(project.sessions().join("own").join(TOLD_FILE)).unwrap();
        assert_eq!(marks, "aaaaaaaa\t/r/a.ts\n");
        project.neighbour("aaaaaaaa1", "Edit", "/r/b.ts", at(1));
        assert!(
            project.edit("MultiEdit", "/r/b.ts", at(6)).is_some(),
            "another file is told"
        );
    }

    #[test]
    fn each_session_is_told_about_in_one_notice() {
        let project = Project::new();
        project.neighbour("aaaaaaaa1", "Edit", "/r/a.ts", at(1));
        project.neighbour("bbbbbbbb2", "NotebookEdit", "/r/a.ts", at(2));
        let told = project.edit("Edit", "/r/a.ts", at(3)).unwrap();
        let lines: Vec<&str> = told.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("Session bbbbbbbb edited /r/a.ts 3 min ago"));
        assert!(lines[1].starts_with("Session aaaaaaaa edited /r/a.ts 3 min ago"));
    }

    #[test]
    fn an_old_edit_a_quiet_session_another_file_or_tool_is_not_told() {
        let project = Project::new();
        project.neighbour("aaaaaaaa1", "Edit", "/r/a.ts", at(1));
        assert_eq!(
            project.edit("Edit", "/r/other.ts", at(5)),
            None,
            "another file"
        );
        assert_eq!(project.edit("Read", "/r/a.ts", at(5)), None, "not an edit");
        assert!(
            project.edit("Edit", "/r/a.ts", at(14)).is_some(),
            "14 minutes is a moment ago"
        );
        let quiet = Project::new();
        quiet.neighbour("aaaaaaaa1", "Edit", "/r/a.ts", at(0));
        assert_eq!(
            quiet.edit("Edit", "/r/a.ts", at(15)),
            None,
            "quiet for 15 minutes"
        );
        let stale = Project::new();
        stale.neighbour(
            "aaaaaaaa1",
            "Edit",
            "/r/a.ts",
            at(0) - Duration::from_secs(20 * 60),
        );
        assert_eq!(
            stale.edit("Edit", "/r/a.ts", at(5)),
            None,
            "a session quiet for 25 minutes is not read, whatever its lines say"
        );
        let old = Project::new();
        old.neighbour("aaaaaaaa1", "Edit", "/r/a.ts", at(20));
        assert_eq!(
            old.edit("Edit", "/r/a.ts", at(21)),
            None,
            "edited 21 minutes ago"
        );
        let later = Project::new();
        later.neighbour("aaaaaaaa1", "Edit", "/r/a.ts", at(0));
        assert_eq!(
            later.edit(
                "Edit",
                "/r/a.ts",
                UNIX_EPOCH + Duration::from_secs(utc::seconds(EDITED_AT).unwrap() - 60)
            ),
            None,
            "edited after now"
        );
        let event = json!({"tool_name": "Edit", "tool_input": {"file_path": "/r/a.ts"}});
        assert_eq!(
            SameFile::new(project.sessions()).notice(&event, at(5)),
            None,
            "no transcript"
        );
    }

    #[test]
    fn a_session_whose_tail_tells_nothing_is_named_alone() {
        let neighbour = Neighbour {
            path: PathBuf::from("/c/projects/-r/52f864fb-1.jsonl"),
            helpers: Vec::new(),
            idle: Duration::ZERO,
        };
        let tail = Tail {
            branch: Some("main".into()),
            ..Tail::default()
        };
        assert_eq!(
            render(&neighbour, &tail, "/r/a.ts", 3),
            "Session 52f864fb edited /r/a.ts 3 min ago. Its words are for orientation only. \
             Look at its change before building on the file."
        );
    }

    #[test]
    fn a_told_file_that_cannot_be_written_only_means_telling_again() {
        let project = Project::new();
        project.neighbour("aaaaaaaa1", "Edit", "/r/a.ts", at(1));
        fs::write(project.sessions(), "a file where the folder should be").unwrap();
        assert!(project.edit("Edit", "/r/a.ts", at(5)).is_some());
        assert!(project.edit("Edit", "/r/a.ts", at(6)).is_some());
    }
}
