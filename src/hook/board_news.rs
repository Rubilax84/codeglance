//! The board in a Claude Code session without the agent asking: what is on
//! it when the session starts, what others wrote since at the next prompt
//! or tool call, and, after an edit, who else claimed the file. What the
//! session saw, its own name on the board and the claims it heard of are
//! kept in its own folder, so each is said once. A call that finds the
//! board unchanged since the last look costs two small reads and a stat.

use crate::board::{
    Board, Entry, ORIENTATION, alive, claims_of, entry_line, news, open_claims, parent, reader_in,
    render, shown,
};
use crate::neighbours::edited_path;
use crate::recall::{session_dir, session_name};
use crate::repo::Root;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// The newest entry this session was shown, in microseconds.
const SEEN_FILE: &str = "board-seen";
/// The session's own name on the board, read from a board answer.
const SELF_FILE: &str = "board-self";
/// The claims the session was told of, one `by\tat\tfile` a line.
const TOLD_FILE: &str = "board-told";
/// The repository of the session's directory: `cwd\nroot`.
const PLACE_FILE: &str = "board-place";
/// How far back the first look of a session reaches.
const FIRST_LOOK_MICROS: u64 = 24 * 60 * 60 * 1_000_000;
/// At most this many entries at one prompt or tool call, the newest.
const NEWS_AT_ONCE: usize = 5;
const NEWS_CHARS: usize = 200;
/// The tools whose answers may name the session's seat.
const BASH_TOOL: &str = "Bash";
const SERVER_NAME: &str = "codeglance";
const LOOK_TOOL_SUFFIX: &str = "__board";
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
        let (memory, board, _) = self.open(event)?;
        let entries = board.entries();
        let own = parent();
        let marks: Vec<_> = board
            .present()
            .into_iter()
            .filter(|mark| own.is_none() || mark.parent != own)
            .collect();
        let claims = open_claims(&entries, now, alive);
        let fresh = news(&entries, now.saturating_sub(FIRST_LOOK_MICROS), None);
        memory.write(SEEN_FILE, &newest(&entries).to_string());
        if marks.is_empty() && claims.is_empty() && fresh.is_empty() {
            return None;
        }
        let shown = &fresh[fresh.len().saturating_sub(NEWS_AT_ONCE)..];
        Some(format!(
            "{START_HEADING}\n{}",
            render(None, &marks, &claims, shown, now)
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
        let reader = memory.read(SELF_FILE);
        let reader = reader.as_deref().filter(|name| !name.is_empty());
        let seen: u64 = memory
            .read(SEEN_FILE)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let edited = edited_path(tool, &event["tool_input"]);
        if edited.is_none() && board.written().is_none_or(|written| written <= seen) {
            return None;
        }
        let entries = board.entries();
        if is_board_tool(tool) && tool.ends_with(LOOK_TOOL_SUFFIX) {
            memory.write(SEEN_FILE, &newest(&entries).to_string());
            return None;
        }
        let mut texts = Vec::new();
        if let Some(file) = edited {
            texts.extend(claimed(&memory, &root, &entries, file, reader, now));
        }
        let since = match seen {
            0 => now.saturating_sub(FIRST_LOOK_MICROS),
            seen => seen,
        };
        let fresh = news(&entries, since, reader);
        if !fresh.is_empty() {
            let lines: Vec<String> = fresh[fresh.len().saturating_sub(NEWS_AT_ONCE)..]
                .iter()
                .map(|entry| entry_line(entry, now, NEWS_CHARS))
                .collect();
            texts.push(format!(
                "New on this repository's board:\n{}\n{ORIENTATION}",
                lines.join("\n")
            ));
        }
        memory.write(SEEN_FILE, &newest(&entries).max(seen).to_string());
        (!texts.is_empty()).then(|| texts.join("\n"))
    }

    /// The session's folder and the board of its directory's repository.
    fn open(&self, event: &Value) -> Option<(Memory, Board, String)> {
        let transcript = Path::new(event["transcript_path"].as_str()?);
        let cwd = event["cwd"].as_str()?;
        let memory = Memory {
            dir: session_dir::of(&self.sessions, &session_name(transcript)),
        };
        let root = memory.root_of(cwd)?;
        let board = Board::new(&self.boards, Path::new(&root));
        board.dir().is_dir().then_some((memory, board, root))
    }
}

/// The others' claims on `file` the session was not told of yet.
fn claimed(
    memory: &Memory,
    root: &str,
    entries: &[Entry],
    file: &str,
    reader: Option<&str>,
    now: u64,
) -> Option<String> {
    let relative = Path::new(file)
        .strip_prefix(root)
        .ok()?
        .to_string_lossy()
        .into_owned();
    let claims = open_claims(entries, now, alive);
    let told = memory.read(TOLD_FILE).unwrap_or_default();
    let fresh: Vec<(String, String)> = claims_of(&claims, &relative, reader)
        .into_iter()
        .map(|claim| (format!("{}\t{}\t{relative}", claim.by, claim.at), claim))
        .filter(|(mark, _)| !told.lines().any(|line| line == mark))
        .map(|(mark, claim)| {
            let why = match claim.text.is_empty() {
                true => String::new(),
                false => format!(
                    ": \"{}\"",
                    shown(&crate::neighbours::short(&claim.text, NEWS_CHARS))
                ),
            };
            (
                mark,
                format!("{} claimed {relative}{why}", shown(&claim.by)),
            )
        })
        .collect();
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

#[cfg(test)]
impl BoardNews {
    fn memory_for_test(&self, event: &Value) -> Memory {
        self.open(event).unwrap().0
    }
}

/// The codeglance server's board tools, whatever the client calls the server.
fn is_board_tool(tool: &str) -> bool {
    tool.starts_with("mcp__")
        && tool.contains(SERVER_NAME)
        && ["__board", "__note", "__claim", "__release"]
            .iter()
            .any(|suffix| tool.ends_with(suffix))
}

/// A board command on the command line, whose answer names the seat.
fn is_board_command(tool: &str, input: &Value) -> bool {
    tool == BASH_TOOL
        && input["command"].as_str().is_some_and(|command| {
            ["board", "note", "claim", "release"]
                .iter()
                .any(|name| command.contains(&format!("{SERVER_NAME} {name}")))
        })
}

fn newest(entries: &[Entry]) -> u64 {
    entries.iter().map(|entry| entry.at).max().unwrap_or(0)
}

/// What one session keeps of the board; a failed write only means saying
/// something again.
struct Memory {
    dir: PathBuf,
}

impl Memory {
    fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.dir.join(name)).ok()
    }

    fn write(&self, name: &str, text: &str) {
        if session_dir::create_private_dir(&self.dir).is_ok() {
            let _ = crate::atomic::write_private(&self.dir.join(name), text.as_bytes());
        }
    }

    fn append(&self, name: &str, lines: &[String]) {
        let mut text = self.read(name).unwrap_or_default();
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
        self.write(name, &text);
    }

    /// The repository of `cwd`, found once for each directory the session
    /// works in: finding it asks git.
    fn root_of(&self, cwd: &str) -> Option<String> {
        if let Some(place) = self.read(PLACE_FILE)
            && let Some((known, root)) = place.split_once('\n')
            && known == cwd
        {
            return Some(root.to_owned());
        }
        let root = Root::find(Path::new(cwd))
            .ok()?
            .dir()
            .to_string_lossy()
            .into_owned();
        self.write(PLACE_FILE, &format!("{cwd}\n{root}"));
        Some(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Seat;
    use serde_json::json;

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
            .claim(&["src/a.rs".into()], "split", Some(60), now)
            .unwrap();
        let mine = me.claim(&["src/b.rs".into()], "", None, now).unwrap();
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
        codex.release(&[], now + 3 * MIN).unwrap();
        codex
            .claim(&["src/a.rs".into()], "again", Some(60), now + 4 * MIN)
            .unwrap();
        let again = edit("src/a.rs", now + 5 * MIN).unwrap();
        assert!(again.contains("\"again\""), "a new claim is told: {again}");
        assert!(
            again.contains("New on this repository's board:"),
            "with the news: {again}"
        );
        codex
            .claim(&["src/d.rs".into()], "x\u{1b}[2Jy", Some(60), now + 6 * MIN)
            .unwrap();
        let odd = edit("src/d.rs", now + 7 * MIN).unwrap();
        assert!(odd.contains("claimed src/d.rs: \"x\u{FFFD}[2Jy\""), "{odd}");
        assert!(!odd.contains('\u{1b}'), "{odd}");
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
