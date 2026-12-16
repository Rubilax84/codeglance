//! The board in a Claude Code session without the agent asking: what is on
//! it when the session starts, what others wrote since at the next prompt
//! or tool call, and, after an edit, who else claimed the file or the
//! symbol of it the edit is in (`board::overlap`). What the
//! session saw, its own name on the board and the claims it heard of are
//! kept in its own folder, so each is said once. A call that finds the
//! board unchanged since the last look costs two small reads and a stat.

use super::board_memory::{Memory, SELF_FILE, board_of};
use super::board_tool::{LOOK_TOOL_SUFFIX, is_board_command, is_board_tool};
use super::edit_lines::{EditedFile, edited};
use super::own_claims::Own;
use crate::board::{
    Board, Entry, ORIENTATION, Outlined, Worktree, alive, entry_line, envai_on_path,
    folder_entries, folder_stamp, hits, in_file, latest, look_since, newest, news, open_claims,
    parent, reader_in, render,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The newest entry this session was shown, in microseconds.
const SEEN_FILE: &str = "board-seen";
/// The board's stamp when the session last read it.
const STAMP_FILE: &str = "board-stamp";
/// The claims the session was told of, one `told_mark` a line.
pub(super) const TOLD_FILE: &str = "board-told";
/// At most this many entries at one prompt or tool call, the newest.
const NEWS_AT_ONCE: usize = 5;
const NEWS_CHARS: usize = 200;
const SOURCE_COMPACT: &str = "compact";
const START_HEADING: &str = "The board the agents in this repository share (codeglance: the \
board, note, claim and release tools, or `codeglance board`):";

pub struct BoardNews {
    /// The folder sessions keep their own files in.
    sessions: PathBuf,
    /// The folder of every repository's board.
    boards: PathBuf,
}

impl BoardNews {
    pub fn new(sessions: PathBuf, boards: PathBuf) -> Self {
        BoardNews { sessions, boards }
    }

    /// `SessionStart` of a new session: who else is at the board, the
    /// claims that hold and the latest day's notes; nothing when it is empty.
    pub fn at_start(&self, event: &Value, now: u64) -> Option<String> {
        if event["source"] == SOURCE_COMPACT {
            return None;
        }
        let (memory, board, root) = self.open(event)?;
        let entries = folder_entries(&board, Path::new(&root));
        let own = parent();
        let marks: Vec<_> = board
            .marks()
            .present()
            .into_iter()
            .filter(|mark| own.is_none() || mark.parent != own)
            .collect();
        let claims = open_claims(&entries, now, alive);
        let fresh = news(&entries, look_since(0, now), None);
        memory.write(SEEN_FILE, &newest(&entries).to_string());
        if marks.is_empty() && claims.is_empty() && fresh.is_empty() {
            return None;
        }
        Some(format!(
            "{START_HEADING}\n{}",
            render(
                None,
                &marks,
                &entries,
                &claims,
                latest(&fresh, NEWS_AT_ONCE),
                now,
                envai_on_path()
            )
        ))
    }

    /// `UserPromptSubmit` or `PostToolUse`: the claims of others on a file
    /// just edited, and what others wrote since the session last saw.
    pub fn notice(&self, event: &Value, now: u64) -> Option<String> {
        let (memory, board, root) = self.open(event)?;
        let tool = event["tool_name"].as_str().unwrap_or_default();
        if is_board_tool(tool) || is_board_command(tool, &event["tool_input"]) {
            let answer = event["tool_response"].to_string();
            if let Some(name) = reader_in(&answer.replace("\\n", "\n")) {
                memory.write(SELF_FILE, name);
            }
        }
        let reader = memory.own_name();
        let reader = reader.as_deref();
        let seen: u64 = memory
            .read(SEEN_FILE)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let cwd = Path::new(event["cwd"].as_str().unwrap_or_default());
        let edited = edited(tool, &event["tool_input"], cwd);
        let stamp = folder_stamp(&board, Path::new(&root));
        if edited.is_empty() && (stamp.is_none() || stamp == memory.read(STAMP_FILE)) {
            return None;
        }
        let entries = folder_entries(&board, Path::new(&root));
        memory.write(STAMP_FILE, &stamp.unwrap_or_default());
        if is_board_tool(tool) && tool.ends_with(LOOK_TOOL_SUFFIX) {
            memory.write(SEEN_FILE, &newest(&entries).to_string());
            return None;
        }
        let mut texts = Vec::new();
        let own = Own::of(&memory, event);
        texts.extend(claimed(&memory, &root, &entries, &edited, &own, now));
        let mut fresh = news(&entries, look_since(seen, now), reader);
        fresh.retain(|entry| !own.holds(entry));
        if !fresh.is_empty() {
            let open = open_claims(&entries, now, alive);
            let lines: Vec<String> = latest(&fresh, NEWS_AT_ONCE)
                .iter()
                .map(|entry| entry_line(entry, &open, now, NEWS_CHARS))
                .collect();
            texts.push(format!(
                "New on this repository's board:\n{}\n{ORIENTATION}",
                lines.join("\n")
            ));
        }
        memory.write(SEEN_FILE, &newest(&entries).max(seen).to_string());
        (!texts.is_empty()).then(|| texts.join("\n"))
    }

    /// The folder of the session, or of the subagent, of `event`, and the
    /// board of its directory's repository.
    fn open(&self, event: &Value) -> Option<(Memory, Board, String)> {
        board_of(&self.sessions, &self.boards, event)
    }
}

/// The others' claims the edits of `edited` meet that the session was not
/// told of yet, one sentence for all of them. A claim of `own`'s (its name,
/// or its session: a session and its subagents are one piece of work) is
/// no other's. A file is read (and outlined, for a claim of a symbol) only
/// when someone else claimed in it.
fn claimed(
    memory: &Memory,
    root: &str,
    entries: &[Entry],
    edited: &[EditedFile],
    own: &Own,
    now: u64,
) -> Option<String> {
    let claims: Vec<Entry> = open_claims(entries, now, alive)
        .into_iter()
        .filter(|claim| !own.holds(claim))
        .collect();
    let told = memory.read(TOLD_FILE).unwrap_or_default();
    let symbols = Outlined::new(Worktree(PathBuf::from(root)));
    let mut fresh: Vec<(String, String)> = Vec::new();
    for edit in edited {
        let Ok(relative) = edit.file.strip_prefix(root) else {
            continue;
        };
        let relative = relative.to_string_lossy();
        if !claims.iter().any(|claim| in_file(claim, &relative)) {
            continue;
        }
        for hit in hits(&claims, &relative, &edit.lines(), &symbols) {
            let mark = told_mark(hit.claim, hit.item);
            let known =
                told.lines().any(|line| line == mark) || fresh.iter().any(|(m, _)| *m == mark);
            if !known {
                fresh.push((mark, hit.line(NEWS_CHARS)));
            }
        }
    }
    if fresh.is_empty() {
        return None;
    }
    let (marks, lines): (Vec<String>, Vec<String>) = fresh.into_iter().unzip();
    memory.append(TOLD_FILE, &marks);
    Some(format!(
        "You changed a file another agent claimed on the board: {}. Agree with it (a note on \
         the board) before going on, or leave the file. {ORIENTATION}",
        lines.join("; ")
    ))
}

/// How the told file names a claim's `item` the session was told of.
pub(super) fn told_mark(claim: &Entry, item: &str) -> String {
    format!("{}\t{}\t{item}", claim.by, claim.at)
}

#[cfg(test)]
impl BoardNews {
    fn memory_for_test(&self, event: &Value) -> Memory {
        self.open(event).unwrap().0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Seat;
    use serde_json::json;
    use std::fs;

    const MIN: u64 = 60_000_000;

    struct Place {
        _dir: tempfile::TempDir,
        root: PathBuf,
        boards: PathBuf,
        news: BoardNews,
    }

    impl Place {
        fn new() -> Place {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("repo");
            fs::create_dir_all(root.join("src")).unwrap();
            let git = std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(&root)
                .status()
                .unwrap();
            assert!(git.success());
            let root = root.canonicalize().unwrap();
            let boards = dir.path().join("boards");
            let news = BoardNews::new(dir.path().join("sessions"), boards.clone());
            Place {
                _dir: dir,
                root,
                boards,
                news,
            }
        }

        fn seat(&self, name: &str) -> Seat {
            Seat::named(
                Board::new(&self.boards, &self.root),
                self.root.clone(),
                name,
            )
        }

        fn event(&self, name: &str, extra: Value) -> Value {
            let mut event = json!({
                "hook_event_name": name,
                "transcript_path": "/p/session-1.jsonl",
                "cwd": self.root.join("src"),
            });
            event
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            event
        }

        fn start(&self, now: u64) -> Option<String> {
            self.news.at_start(
                &self.event("SessionStart", json!({"source": "startup"})),
                now,
            )
        }

        fn prompt(&self, now: u64) -> Option<String> {
            self.news
                .notice(&self.event("UserPromptSubmit", json!({})), now)
        }

        fn tool(&self, tool: &str, input: Value, response: &str, now: u64) -> Option<String> {
            let extra = json!({"tool_name": tool, "tool_input": input, "tool_response": response});
            self.news.notice(&self.event("PostToolUse", extra), now)
        }
    }

    #[test]
    fn a_session_starts_with_what_is_on_the_board_and_nothing_without_one() {
        let place = Place::new();
        let now = 100_000 * MIN;
        assert_eq!(place.start(now), None, "no board yet");
        let codex = place.seat("codex");
        codex.note("old news", now - 25 * 60 * MIN).unwrap();
        assert_eq!(place.start(now), None, "older than a day, nothing held");
        codex
            .claims()
            .claim(&["src/a.rs".into()], "split", Some(30), now - MIN)
            .unwrap();
        codex.note("the lock stays", now - MIN).unwrap();
        let start = place.start(now).unwrap();
        assert!(start.starts_with(START_HEADING), "{start}");
        assert!(
            start.contains("- src/a.rs · codex · 29 min left"),
            "{start}"
        );
        assert!(start.contains("codex: the lock stays"), "{start}");
        assert!(!start.contains("old news"), "{start}");
        assert!(!start.contains("You are"), "{start}");
        let compact = place.event("SessionStart", json!({"source": "compact"}));
        assert_eq!(place.news.at_start(&compact, now), None);
        assert_eq!(place.prompt(now), None, "the start saw it all");
        for n in 0..7 {
            codex.note(&format!("burst {n}"), now + n * MIN).unwrap();
        }
        let later = Place {
            news: BoardNews::new(place._dir.path().join("other"), place.boards.clone()),
            ..place
        };
        let start = later.start(now + 10 * MIN).unwrap();
        assert!(
            !start.contains("burst 1"),
            "the newest {NEWS_AT_ONCE}: {start}"
        );
        assert!(
            start.contains("burst 2") && start.contains("burst 6"),
            "{start}"
        );
    }

    #[test]
    fn the_sessions_own_server_is_not_shown_as_another_at_the_board() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let board = Board::new(&place.boards, &place.root);
        let _own = board
            .enter("claude-code 1", std::process::id(), now, &place.root)
            .unwrap();
        assert_eq!(place.start(now), None, "only itself is there");
        let present = board.dir().join("present").join("1");
        fs::write(
            &present,
            format!(
                r#"{{"by":"codex 1","pid":{},"since":1,"parent":1}}"#,
                std::process::id()
            ),
        )
        .unwrap();
        let start = place.start(now).unwrap();
        assert!(start.contains("At the board now: codex 1 ("), "{start}");
        assert!(!start.contains("claude-code 1"), "{start}");
    }

    /// A file system that keeps times to the second (or a clock behind
    /// the writer's) can leave the board's time behind its newest entry.
    #[test]
    fn a_note_is_heard_whatever_time_the_file_system_keeps() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let codex = place.seat("codex 9");
        codex.note("first", now).unwrap();
        place.start(now);
        codex.note("second", now + MIN).unwrap();
        let file = Board::new(&place.boards, &place.root)
            .dir()
            .join("board.jsonl");
        let behind = std::time::UNIX_EPOCH + std::time::Duration::from_micros(now - MIN);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(behind)
            .unwrap();
        let told = place.prompt(now + 2 * MIN).unwrap();
        assert!(told.contains("second"), "{told}");
        assert_eq!(place.prompt(now + 3 * MIN), None, "nothing since");
    }

    /// A board unchanged since the session last read it is not read again:
    /// the stamp alone answers, whatever else the session forgot.
    #[test]
    fn an_unchanged_board_is_not_read_again() {
        let place = Place::new();
        let now = 100_000 * MIN;
        place.seat("codex 9").note("old news", now).unwrap();
        place.start(now);
        assert_eq!(place.prompt(now + MIN), None);
        let memory = place.news.memory_for_test(&place.event("x", json!({})));
        memory.write(SEEN_FILE, "0");
        assert_eq!(place.prompt(now + 2 * MIN), None, "the stamp is unchanged");
    }

    /// A subagent reads the board as an agent of its own: what it was told
    /// is not marked seen for its session, and its own name is its own.
    #[test]
    fn a_subagent_hears_the_news_apart_from_its_session() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let codex = place.seat("codex 9");
        place.start(now);
        codex.note("the cache key stays sha1", now + MIN).unwrap();
        let in_subagent = |extra: Value, at: u64| {
            let mut extra = extra;
            extra["agent_id"] = json!("a1b2c3d4");
            place.news.notice(&place.event("PostToolUse", extra), at)
        };
        let told = in_subagent(
            json!({"tool_name": "Read", "tool_input": {}}),
            now + 2 * MIN,
        )
        .unwrap();
        assert!(told.contains("the cache key stays sha1"), "{told}");
        let lead = place.prompt(now + 3 * MIN).unwrap();
        assert!(
            lead.contains("the cache key stays sha1"),
            "the lead hears it too: {lead}"
        );
        let named = json!({"tool_name": "mcp__codeglance__note", "tool_input": {},
            "tool_response": "You are claude-code 7 / a1b2c3d4 on this board.\nNoted"});
        in_subagent(named, now + 4 * MIN);
        place
            .seat("claude-code 7 / a1b2c3d4")
            .note("helper done", now + 5 * MIN)
            .unwrap();
        let lead = place.prompt(now + 6 * MIN).unwrap();
        assert!(
            lead.contains("helper done"),
            "the lead hears its subagent: {lead}"
        );
        let sub = in_subagent(
            json!({"tool_name": "Read", "tool_input": {}}),
            now + 7 * MIN,
        );
        assert_eq!(sub, None, "its own note is not news to it");
    }

    #[test]
    fn what_others_write_comes_once_and_the_sessions_own_entries_never() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let (me, codex) = (place.seat("claude-code 7"), place.seat("codex 9"));
        codex.note("first", now - 2 * MIN).unwrap();
        place.start(now);
        assert_eq!(place.prompt(now), None, "nothing new");
        codex.note("second", now + MIN).unwrap();
        let told = place.prompt(now + 2 * MIN).unwrap();
        assert!(told.contains("- 1 min ago · codex 9: second"), "{told}");
        assert!(!told.contains("first"), "{told}");
        assert!(told.contains(ORIENTATION), "{told}");
        assert_eq!(place.prompt(now + 3 * MIN), None, "once");

        let answer = me.note("mine", now + 4 * MIN).unwrap();
        assert_eq!(
            place.tool(
                "mcp__codeglance__note",
                json!({"text": "mine"}),
                &answer,
                now + 4 * MIN
            ),
            None,
            "its own note, known by the name in the answer"
        );
        assert_eq!(place.prompt(now + 5 * MIN), None);
        assert_eq!(
            place
                .news
                .memory_for_test(&place.event("x", json!({})))
                .read(SELF_FILE),
            Some("claude-code 7".into())
        );

        for n in 0..7 {
            codex
                .note(&format!("burst {n}"), now + (10 + n) * MIN)
                .unwrap();
        }
        let burst = place.prompt(now + 20 * MIN).unwrap();
        assert!(
            !burst.contains("burst 1") && burst.contains("burst 2"),
            "{burst}"
        );
        assert!(
            burst.contains("burst 6"),
            "the newest {NEWS_AT_ONCE}: {burst}"
        );

        codex.note("seen by looking", now + 21 * MIN).unwrap();
        let look = place.tool(
            "mcp__plugin_codeglance_codeglance__board",
            json!({}),
            "You are claude-code 7 on this board.",
            now + 22 * MIN,
        );
        assert_eq!(look, None, "it just looked");
        assert_eq!(place.prompt(now + 23 * MIN), None);
    }

    #[test]
    fn an_edit_of_a_file_another_claimed_is_told_once_and_ones_own_claim_never() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let (me, codex) = (place.seat("claude-code 7"), place.seat("codex 9"));
        codex
            .claims()
            .claim(&["src/a.rs".into()], "split", Some(60), now)
            .unwrap();
        let mine = me
            .claims()
            .claim(&["src/b.rs".into()], "", None, now)
            .unwrap();
        place.tool(
            "Bash",
            json!({"command": "codeglance claim src/b.rs --as 'claude-code 7'"}),
            &mine,
            now,
        );
        let edit = |file: &str, at: u64| {
            place.tool("Edit", json!({"file_path": place.root.join(file)}), "", at)
        };
        let told = edit("src/a.rs", now + MIN).unwrap();
        assert!(
            told.starts_with("You changed a file another agent claimed on the board: codex 9 claimed src/a.rs: \"split\""),
            "{told}"
        );
        assert_eq!(edit("src/a.rs", now + 2 * MIN), None, "once");
        assert_eq!(edit("src/b.rs", now + 2 * MIN), None, "its own");
        assert_eq!(edit("src/c.rs", now + 2 * MIN), None, "nobody's");
        codex.claims().release(&[], now + 3 * MIN).unwrap();
        codex
            .claims()
            .claim(&["src/a.rs".into()], "again", Some(60), now + 4 * MIN)
            .unwrap();
        let again = edit("src/a.rs", now + 5 * MIN).unwrap();
        assert!(again.contains("\"again\""), "a new claim is told: {again}");
        assert!(
            again.contains("New on this repository's board:"),
            "with the news: {again}"
        );
        codex
            .claims()
            .claim(&["src/d.rs".into()], "x\u{1b}[2Jy", Some(60), now + 6 * MIN)
            .unwrap();
        let odd = edit("src/d.rs", now + 7 * MIN).unwrap();
        assert!(odd.contains("claimed src/d.rs: \"x\u{FFFD}[2Jy\""), "{odd}");
        assert!(!odd.contains('\u{1b}'), "{odd}");

        codex
            .claims()
            .claim(&["src/e.rs".into()], "brief", Some(60), now + 8 * MIN)
            .unwrap();
        codex
            .claims()
            .claim(&["src/f.rs".into()], "long", Some(60), now + 8 * MIN + 1)
            .unwrap();
        codex
            .claims()
            .release(&["src/e.rs".into()], now + 9 * MIN)
            .unwrap();
        let news = place.prompt(now + 10 * MIN).unwrap();
        assert!(
            news.contains("claimed src/e.rs: \"brief\" (ended)\n"),
            "a claim released since is news that says so: {news}"
        );
        assert!(
            news.contains("claimed src/f.rs: \"long\"\n"),
            "one that holds is not marked: {news}"
        );
    }

    #[test]
    fn a_claim_the_session_made_under_another_name_is_its_own() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let session = "0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f";
        let claim = |by: &str, file: &str, session: &str| {
            let claim = Entry::claim(by, vec![file.into()], "on edit", now, now + 60 * MIN, None)
                .unwrap()
                .with_session(Some(session));
            Board::new(&place.boards, &place.root)
                .append(&claim, &place.root)
                .unwrap();
        };
        claim("claude-code 7", "src/a.rs", session);
        claim(
            "codex 9",
            "src/b.rs",
            "7e8f0b7d-3c1e-5f2a-4c8e-9d613a4b5c6d",
        );
        let edit = |file: &str| {
            let extra = json!({
                "tool_name": "Edit",
                "tool_input": {"file_path": place.root.join(file)},
                "tool_response": "",
                "session_id": session,
                "agent_id": "a1b2",
            });
            place
                .news
                .notice(&place.event("PostToolUse", extra), now + MIN)
        };
        let first = edit("src/a.rs").unwrap();
        assert!(!first.contains("claude-code 7"), "its session's: {first}");
        assert!(!first.contains("You changed"), "its session's: {first}");
        assert!(first.contains("codex 9 claimed src/b.rs"), "news: {first}");
        let told = edit("src/b.rs").unwrap();
        assert!(
            told.starts_with("You changed a file another agent claimed on the board: codex 9"),
            "another session's: {told}"
        );
    }

    #[test]
    fn a_codex_patch_is_told_of_the_claims_on_each_file_it_changes_in_one_sentence() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let other = place.seat("claude-code 4");
        other
            .claims()
            .claim(
                &["src/a.rs".into(), "src/b.rs".into()],
                "split",
                Some(60),
                now,
            )
            .unwrap();
        let patch = |at: u64| {
            let patch = "*** Begin Patch\n*** Update File: a.rs\n@@\n-x\n+y\n\
                         *** Add File: b.rs\n+z\n*** Update File: c.rs\n@@\n-p\n+q\n\
                         *** Delete File: /elsewhere/src/a.rs\n*** End Patch";
            place.tool("apply_patch", json!({ "command": patch }), "", at)
        };
        let told = patch(now + MIN).unwrap();
        assert!(
            told.starts_with(
                "You changed a file another agent claimed on the board: claude-code 4 claimed \
                 src/a.rs: \"split\"; claude-code 4 claimed src/b.rs: \"split\". "
            ),
            "{told}"
        );
        assert_eq!(told.matches("You changed").count(), 1, "{told}");
        assert_eq!(patch(now + 2 * MIN), None, "once");
    }

    const CART: &str = "export class Cart {\n  add(x: number) {\n    return x;\n  }\n\n  total() {\n    return 1;\n  }\n}\n";

    #[test]
    fn an_edit_is_told_of_a_claimed_symbol_only_when_it_is_in_it() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let file = place.root.join("src/cart.ts");
        fs::write(&file, CART).unwrap();
        let codex = place.seat("codex 9");
        codex
            .claims()
            .claim(&["src/cart.ts#Cart.total".into()], "totals", Some(60), now)
            .unwrap();
        let edit = |new: &str, at: u64| {
            place.tool(
                "Edit",
                json!({"file_path": file, "old_string": "x", "new_string": new}),
                "",
                at,
            )
        };
        let news = place.prompt(now + MIN);
        assert!(news.is_some(), "the claim itself is news once");
        assert_eq!(edit("return x;", now + 2 * MIN), None, "another function");
        let told = edit("return 1;", now + 3 * MIN).unwrap();
        assert!(
            told.starts_with(
                "You changed a file another agent claimed on the board: codex 9 claimed \
                 src/cart.ts#Cart.total: \"totals\""
            ),
            "{told}"
        );
        assert_eq!(edit("return 1;", now + 4 * MIN), None, "once");
        codex
            .claims()
            .claim(
                &["src/cart.ts#Cart.gone".into()],
                "",
                Some(60),
                now + 5 * MIN,
            )
            .unwrap();
        place.prompt(now + 6 * MIN);
        let gone = edit("return x;", now + 7 * MIN).unwrap();
        assert!(
            gone.contains("codex 9 claimed src/cart.ts#Cart.gone (not found now)"),
            "{gone}"
        );
    }

    #[test]
    fn a_file_written_whole_meets_every_claimed_symbol_of_it() {
        let place = Place::new();
        let now = 100_000 * MIN;
        let file = place.root.join("src/cart.ts");
        fs::write(&file, CART).unwrap();
        place
            .seat("codex 9")
            .claims()
            .claim(
                &[
                    "src/cart.ts#Cart.add".into(),
                    "src/cart.ts#Cart.total".into(),
                ],
                "",
                Some(60),
                now,
            )
            .unwrap();
        place.prompt(now + MIN);
        let edit = place.tool(
            "Edit",
            json!({"file_path": file, "new_string": "return x;"}),
            "",
            now + 2 * MIN,
        );
        assert!(
            edit.is_some_and(|told| !told.contains("Cart.total")),
            "one item of the claim"
        );
        let told = place
            .tool(
                "Write",
                json!({"file_path": file, "content": CART}),
                "",
                now + 3 * MIN,
            )
            .unwrap();
        assert!(
            told.contains("codex 9 claimed src/cart.ts#Cart.total") && !told.contains("Cart.add"),
            "the other item of the same claim is told, the one told is not again: {told}"
        );
    }

    #[test]
    fn only_the_board_tools_and_commands_name_the_seat() {
        assert!(is_board_tool("mcp__codeglance__claim"));
        assert!(is_board_tool("mcp__plugin_x_codeglance__board"));
        assert!(!is_board_tool("mcp__codeglance__map_file"));
        assert!(!is_board_tool("mcp__other__board"));
        assert!(!is_board_tool("codeglance__board"));
        let command = |text: &str| is_board_command("Bash", &json!({"command": text}));
        assert!(command("codeglance note hi --as x"));
        assert!(!command("cat src/board/view.rs"));
        assert!(!is_board_command(
            "Read",
            &json!({"command": "codeglance note"})
        ));
    }
}
