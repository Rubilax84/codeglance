//! The files this context changed, as its transcript shows: an `Edit`,
//! `MultiEdit`, `Write` or `NotebookEdit` it called. A long file it
//! changed is one it works on, and its whole read runs.
//!
//! A transcript can be hundreds of megabytes, so it is read once, from
//! where the last look stopped: the context keeps how far it read and the
//! files it found in one small file (`Memory`). A look reads at most
//! `SCAN_MAX_BYTES` from the end of what is new; an edit further back,
//! the first time a long transcript is looked at, is not seen. A
//! subagent's own calls are in its own transcript, beside its session's.
//! Codex's transcript is not read: its patches are not in this shape.

use crate::hook::board_memory::{AGENT_ID, Memory};
use crate::neighbours::edited_path;
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Where the context keeps how far it read and the files it changed.
const EDITED_FILE: &str = "edited-files";
/// The most of a transcript one look reads, from the end of what is new.
pub const SCAN_MAX_BYTES: u64 = 4 << 20;
/// The most files kept: an older one is dropped.
const EDITED_CAP: usize = 256;
/// What a line holding a call of a tool has; others are not parsed.
const TOOL_USE: &str = "\"tool_use\"";
/// Where Claude Code keeps a session's subagents' transcripts, beside it.
const SUBAGENTS_DIR: &str = "subagents";

/// The files the context changed, canonical.
pub struct Edited {
    files: Vec<PathBuf>,
}

impl Edited {
    /// What the transcript of `event`'s context shows it changed, read on
    /// from where the last look stopped.
    pub fn of(memory: &Memory, event: &Value) -> Edited {
        let kept = memory.read(EDITED_FILE).unwrap_or_default();
        let mut lines = kept.lines();
        let cursor: u64 = lines.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let mut files: Vec<PathBuf> = lines.map(PathBuf::from).collect();
        let Some((read_to, found)) = transcript_of(event).and_then(|path| scan(&path, cursor))
        else {
            return Edited { files };
        };
        if read_to == cursor {
            return Edited { files };
        }
        for file in found {
            files.retain(|kept| *kept != file);
            files.push(file);
        }
        let dropped = files.len().saturating_sub(EDITED_CAP);
        files.drain(..dropped);
        let mut text = read_to.to_string();
        for file in &files {
            text.push('\n');
            text.push_str(&file.to_string_lossy());
        }
        memory.write(EDITED_FILE, &text);
        Edited { files }
    }

    /// Whether the context changed `file` (canonical).
    pub fn has(&self, file: &Path) -> bool {
        self.files.iter().any(|edited| edited == file)
    }
}

/// The transcript of `event`'s context: a subagent's own, beside its
/// session's, for an id that is a plain name.
fn transcript_of(event: &Value) -> Option<PathBuf> {
    let session = PathBuf::from(event["transcript_path"].as_str()?);
    let Some(agent) = event[AGENT_ID].as_str() else {
        return Some(session);
    };
    crate::board::session_id(agent)?;
    let folder = session.with_extension("");
    Some(
        folder
            .join(SUBAGENTS_DIR)
            .join(format!("agent-{agent}.jsonl")),
    )
}

/// How far the transcript at `path` was read and the files changed in it
/// past `cursor`, a line's start; a transcript shorter than that was
/// replaced and is read from its start. `None` when it is no regular file.
pub fn scan(path: &Path, cursor: u64) -> Option<(u64, Vec<PathBuf>)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let length = meta.len();
    let cursor = if cursor > length { 0 } else { cursor };
    let start = cursor.max(length.saturating_sub(SCAN_MAX_BYTES));
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(length - start).read_to_end(&mut bytes).ok()?;
    // A start past the cursor is inside a line: its rest is no call.
    let first = match start > cursor {
        true => bytes
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |at| at + 1),
        false => 0,
    };
    let end = bytes
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(first, |at| at + 1);
    let whole = bytes.get(first..end.max(first)).unwrap_or_default();
    let found = String::from_utf8_lossy(whole)
        .lines()
        .filter(|line| line.contains(TOOL_USE))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .flat_map(|line| edits_of(&line))
        .collect();
    Some((start + end.max(first) as u64, found))
}

/// The files a transcript line's calls change, canonical; a file that is
/// gone is none.
fn edits_of(line: &Value) -> Vec<PathBuf> {
    let Some(blocks) = line["message"]["content"].as_array() else {
        return Vec::new();
    };
    blocks
        .iter()
        .filter(|block| block["type"] == "tool_use")
        .filter_map(|block| edited_path(block["name"].as_str()?, &block["input"]))
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn edit_line(tool: &str, file: &Path) -> String {
        let line = json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "name": tool, "input": {"file_path": file}},
        ]}});
        format!("{line}\n")
    }

    /// `count` files that exist, canonical.
    fn files(dir: &Path, count: usize) -> Vec<PathBuf> {
        (0..count)
            .map(|n| {
                let file = dir.join(format!("f{n}.rs"));
                fs::write(&file, "x").unwrap();
                fs::canonicalize(file).unwrap()
            })
            .collect()
    }

    #[test]
    fn a_look_reads_on_from_its_cursor_and_leaves_a_line_still_written() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b] = files(dir.path(), 2).try_into().unwrap();
        let transcript = dir.path().join("t.jsonl");
        fs::write(&transcript, edit_line("Edit", &a)).unwrap();
        let (cursor, found) = scan(&transcript, 0).unwrap();
        assert_eq!(
            (cursor, found),
            (fs::metadata(&transcript).unwrap().len(), vec![a.clone()])
        );
        let whole = edit_line("Write", &b);
        let (half, rest) = whole.split_at(whole.len() / 2);
        fs::write(&transcript, format!("{}{half}", edit_line("Edit", &a))).unwrap();
        assert_eq!(
            scan(&transcript, cursor),
            Some((cursor, vec![])),
            "half a line"
        );
        let mut text = fs::read_to_string(&transcript).unwrap();
        text.push_str(rest);
        fs::write(&transcript, text).unwrap();
        assert_eq!(scan(&transcript, cursor).unwrap().1, vec![b]);
    }

    #[test]
    fn a_shorter_transcript_is_read_from_its_start_and_a_folder_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let [a] = files(dir.path(), 1).try_into().unwrap();
        let transcript = dir.path().join("t.jsonl");
        fs::write(&transcript, edit_line("NotebookEdit", &a)).unwrap();
        assert_eq!(
            scan(&transcript, 1 << 30).unwrap().1,
            Vec::<PathBuf>::new(),
            "{}",
            "notebook_path is its field"
        );
        let notebook = json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "name": "NotebookEdit", "input": {"notebook_path": a}},
        ]}});
        fs::write(&transcript, format!("{notebook}\n")).unwrap();
        assert_eq!(scan(&transcript, 1 << 30).unwrap().1, vec![a]);
        assert_eq!(scan(dir.path(), 0), None);
        assert_eq!(scan(&dir.path().join("missing"), 0), None);
    }

    #[test]
    fn only_the_last_bytes_of_a_long_transcript_are_read_from_a_whole_line() {
        let dir = tempfile::tempdir().unwrap();
        let [early, late, gone] = files(dir.path(), 3).try_into().unwrap();
        fs::remove_file(&gone).unwrap();
        let filler = format!("{}\n", json!({"type": "user", "text": "y".repeat(1000)}));
        let mut text = edit_line("Edit", &early);
        while (text.len() as u64) < SCAN_MAX_BYTES {
            text.push_str(&filler);
        }
        text.push_str(&edit_line("Edit", &gone));
        text.push_str(&edit_line("Edit", &late));
        let transcript = dir.path().join("t.jsonl");
        fs::write(&transcript, &text).unwrap();
        let (cursor, found) = scan(&transcript, 0).unwrap();
        assert_eq!(
            found,
            vec![late],
            "the early edit is past the bound, the gone file is none"
        );
        assert_eq!(cursor, text.len() as u64);
    }

    #[test]
    fn the_rest_of_a_line_cut_by_the_bound_is_never_read_as_a_call() {
        let dir = tempfile::tempdir().unwrap();
        let [cut, late] = files(dir.path(), 2).try_into().unwrap();
        // The bound falls where an edit's text starts inside a longer line.
        let (edit, late_line) = (edit_line("Edit", &cut), edit_line("Edit", &late));
        let edit = edit.trim_end();
        let filler = SCAN_MAX_BYTES as usize - edit.len() - 1 - late_line.len();
        let text = format!("prefix {edit}\n{}\n{late_line}", "y".repeat(filler - 1));
        let transcript = dir.path().join("t.jsonl");
        fs::write(&transcript, &text).unwrap();
        assert_eq!(scan(&transcript, 0).unwrap().1, vec![late]);
    }

    #[test]
    fn the_files_found_are_kept_with_the_cursor_newest_last_and_capped() {
        let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let transcript = dir.path().join("t.jsonl");
        let event = json!({"transcript_path": transcript});
        let memory = Memory::of(sessions.path(), &event).unwrap();
        let all = files(dir.path(), EDITED_CAP + 2);
        let text: String = all.iter().map(|file| edit_line("Edit", file)).collect();
        fs::write(&transcript, &text).unwrap();
        let edited = Edited::of(&memory, &event);
        assert!(!edited.has(&all[1]) && edited.has(&all[2]) && edited.has(&all[EDITED_CAP + 1]));
        // The same length again: nothing new is read, what was found stays.
        fs::write(&transcript, " ".repeat(text.len())).unwrap();
        assert!(Edited::of(&memory, &event).has(&all[EDITED_CAP + 1]));
        let kept = memory.read(EDITED_FILE).unwrap();
        assert_eq!(kept.lines().next(), Some(text.len().to_string().as_str()));
        assert_eq!(kept.lines().count(), EDITED_CAP + 1);
        let none = json!({});
        assert!(
            !Edited::of(&memory, &none).has(&all[1]),
            "no transcript: what was kept"
        );
        assert!(Edited::of(&memory, &none).has(&all[EDITED_CAP + 1]));
    }
}
