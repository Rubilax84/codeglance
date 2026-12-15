//! Why the hook claims a file: the session's task, as its title names it
//! (its app or `/rename` set it), else the branch the checkout is on. The
//! words of the session's requests are never written to the board. Marked
//! `on edit`, so the board tells the hook's claims from an agent's own.

use crate::hook::board_memory::Memory;
use crate::neighbours::Tail;
use crate::repo::branch;
use crate::transcript;
use serde_json::Value;
use std::path::Path;

/// Said of every claim the hook makes.
pub const ON_EDIT: &str = "on edit";
/// The session's title, once looked up: `=title`, or `-` for none.
const TITLE_FILE: &str = "edit-claim-title";
const TITLED: char = '=';
const UNTITLED: &str = "-";

/// The reason for a claim in the session of `event`, in `root`.
pub fn of(memory: &Memory, event: &Value, root: &Path) -> String {
    match title(memory, event).or_else(|| branch(root)) {
        Some(task) => format!("{task} · {ON_EDIT}"),
        None => ON_EDIT.to_owned(),
    }
}

/// The session's title: read from the end of its transcript once a
/// session, the answer kept, since that read is the costly part.
fn title(memory: &Memory, event: &Value) -> Option<String> {
    if let Some(kept) = memory.read(TITLE_FILE) {
        return kept.strip_prefix(TITLED).map(str::to_owned);
    }
    let found = event["transcript_path"]
        .as_str()
        .and_then(|path| transcript::allowed(Path::new(path)).ok())
        .and_then(|path| Tail::read(&path))
        .and_then(|tail| tail.title);
    let kept = found
        .as_ref()
        .map_or(UNTITLED.to_owned(), |title| format!("{TITLED}{title}"));
    memory.write(TITLE_FILE, &kept);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    struct Session {
        home: tempfile::TempDir,
        transcript: std::path::PathBuf,
        root: std::path::PathBuf,
    }

    impl Session {
        fn new(lines: &[Value]) -> Session {
            let home = tempfile::tempdir().unwrap();
            let folder = home.path().join(".claude/projects/-repo");
            fs::create_dir_all(&folder).unwrap();
            let transcript = folder.join("s1.jsonl");
            let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
            fs::write(&transcript, text).unwrap();
            let root = home.path().join("repo");
            fs::create_dir_all(root.join(".git")).unwrap();
            fs::write(root.join(".git/HEAD"), "ref: refs/heads/feat/7\n").unwrap();
            Session {
                home,
                transcript,
                root,
            }
        }

        fn reason(&self) -> String {
            let event = json!({"transcript_path": self.transcript});
            let memory = Memory::of_session(&self.home.path().join("sessions"), &event).unwrap();
            of(&memory, &event, &self.root)
        }
    }

    #[test]
    fn the_title_is_the_reason_and_it_is_looked_up_once_a_session() {
        let session = Session::new(&[
            json!({"type": "last-prompt", "lastPrompt": "secret words of the user"}),
            json!({"type": "custom-title", "customTitle": "Claim on edit"}),
        ]);
        assert_eq!(session.reason(), "Claim on edit · on edit");
        fs::write(&session.transcript, "").unwrap();
        assert_eq!(session.reason(), "Claim on edit · on edit", "kept");
    }

    #[test]
    fn without_a_title_the_branch_is_the_reason_and_without_either_on_edit_alone() {
        let session = Session::new(&[json!({"type": "last-prompt", "lastPrompt": "secret"})]);
        assert_eq!(session.reason(), "feat/7 · on edit");
        fs::write(session.root.join(".git/HEAD"), "0123abcd\n").unwrap();
        assert_eq!(session.reason(), "on edit", "detached, no title");
    }

    #[test]
    fn a_transcript_outside_a_claude_configuration_is_not_read() {
        let session = Session::new(&[]);
        let outside = session.home.path().join("elsewhere.jsonl");
        fs::write(
            &outside,
            format!(
                "{}\n",
                json!({"type": "custom-title", "customTitle": "planted"})
            ),
        )
        .unwrap();
        let event = json!({"transcript_path": outside});
        let memory = Memory::of_session(&session.home.path().join("sessions"), &event).unwrap();
        assert_eq!(of(&memory, &event, &session.root), "feat/7 · on edit");
    }
}
