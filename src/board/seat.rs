//! One agent at the board: what it reads and writes there, under one name.
//! The MCP server holds a seat for the session it serves: its name is the
//! agent's tool and the server's process, its claims end with the process,
//! and it remembers what it has shown. The command line takes a seat under
//! the name it is given and shows the latest day.

use super::claims::Claims;
use super::entry::Entry;
use super::folder_look::entries as folder_entries;
use super::presence::{MarkGuard, alive};
use super::recall::envai_on_path;
use super::store::Board;
use super::view::{
    MICROS_PER_MINUTE, latest, look_since, newest, news, open_claims, render, you_are,
};
use anyhow::Result;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// The most entries one look shows: the newest.
pub const NEWS_SHOWN: usize = 10;
/// As much of a subagent's id as its seat's name shows.
const HELPER_CHARS: usize = 8;
/// Where a subagent's seat name continues its session's.
pub(super) const HELPER_MARK: &str = " / ";
/// The least time between two notes that the server was called: a call
/// costs a write to the mark, and a minute is fine for a lapse of an hour.
const SEEN_EVERY: u64 = MICROS_PER_MINUTE;

pub struct Seat {
    board: Board,
    root: PathBuf,
    /// The process that serves the agent, when one does.
    pid: Option<u32>,
    name: OnceLock<String>,
    /// The newest entry shown, in microseconds; 0 before the first look.
    seen: Mutex<u64>,
    /// The marks of the process, at its own board and at the board of each
    /// repository of a folder it claimed in, gone with the last seat of the
    /// process. Shared with its subagents' seats: the server notes a call on
    /// the main seat (`called`), and a mark a subagent made must be kept
    /// alive by it too, or every claim of the session at that board lapses.
    marks: Arc<Mutex<Vec<(Board, MarkGuard)>>>,
    /// When the server was last noted as called, in microseconds.
    called: AtomicU64,
    /// The session of a seat no process holds, as its caller was told
    /// (`in_session`); a served seat's is named on its mark instead.
    told_session: Option<String>,
}

impl Seat {
    /// A seat for the process `pid` serving an agent not named yet.
    pub fn served(board: Board, root: PathBuf, pid: u32) -> Seat {
        Seat::new(board, root, Some(pid))
    }

    /// A seat under `name`, held by no process.
    pub fn named(board: Board, root: PathBuf, name: &str) -> Seat {
        let seat = Seat::new(board, root, None);
        let _ = seat.name.set(name.to_owned());
        seat
    }

    /// The seat of the subagent `agent` of the agent this seat serves: a
    /// name of its own, what it has seen, its own claims, which end with
    /// the same process.
    pub fn helper(&self, agent: &str) -> Seat {
        let mut seat = Seat::new(self.board.clone(), self.root.clone(), self.pid);
        seat.marks = Arc::clone(&self.marks);
        let short: String = agent.chars().take(HELPER_CHARS).collect();
        let _ = seat.name.set(format!("{} / {short}", self.name()));
        seat
    }

    fn new(board: Board, root: PathBuf, pid: Option<u32>) -> Seat {
        Seat {
            board,
            root,
            pid,
            name: OnceLock::new(),
            seen: Mutex::new(0),
            marks: Arc::new(Mutex::new(Vec::new())),
            called: AtomicU64::new(0),
            told_session: None,
        }
    }

    /// The seat in `session`, for the entries it writes, which keep it only
    /// when it is plain (`Entry::with_session`). Only a seat no process
    /// holds goes by it: a served seat's session is the one named on its
    /// server's mark.
    pub fn in_session(mut self, session: Option<&str>) -> Seat {
        self.told_session = session.map(str::to_owned);
        self
    }

    /// Names the seat after the agent's tool and marks it present; once.
    pub fn sit(&self, agent: &str, now: u64) -> Result<()> {
        let Some(pid) = self.pid else {
            return Ok(());
        };
        let tool: String = agent
            .chars()
            .filter(|c| !c.is_whitespace() && !c.is_control() && *c != '"')
            .take(40)
            .collect();
        let tool = if tool.is_empty() {
            "agent".to_owned()
        } else {
            tool
        };
        if self.name.set(format!("{tool} {pid}")).is_err() {
            return Ok(());
        }
        let mark = self.board.enter(&self.name(), pid, now, &self.root)?;
        self.marks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((self.board.clone(), mark));
        Ok(())
    }

    /// Notes that the agent this seat serves just used the server, at most
    /// once a `SEEN_EVERY`: its claims end `LAPSE_AFTER` after the last
    /// call, so one that went away without releasing them lets go.
    pub fn called(&self, now: u64) {
        let Some(pid) = self.pid else {
            return;
        };
        if now.saturating_sub(self.called.load(Ordering::Relaxed)) < SEEN_EVERY {
            return;
        }
        self.called.store(now, Ordering::Relaxed);
        for (board, _) in self.marks.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            board.marks().touch(pid);
        }
    }

    /// Names the session of the agent this seat serves on the server's mark,
    /// for a client that says it in its calls; `session` must be plain
    /// (`session_id`). A seat no process holds has no mark to name.
    pub fn name_session(&self, session: &str) {
        if let Some(pid) = self.pid {
            self.board.marks().name_session_of(pid, session);
        }
    }

    /// The seat's name on the board.
    pub fn name(&self) -> String {
        match (self.name.get(), self.pid) {
            (Some(name), _) => name.clone(),
            (None, Some(pid)) => format!("agent {pid}"),
            (None, None) => "agent".to_owned(),
        }
    }

    /// Who is at the board, the claims that hold and what is new since the
    /// last look (the latest day at the first), the newest `NEWS_SHOWN`.
    pub fn look(&self, now: u64) -> String {
        let name = self.name();
        let entries = folder_entries(&self.board, &self.root);
        let marks: Vec<_> = self
            .board
            .marks()
            .present()
            .into_iter()
            .filter(|mark| Some(mark.pid) != self.pid)
            .collect();
        let claims = open_claims(&entries, now, alive);
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = news(&entries, look_since(*seen, now), Some(&name));
        *seen = newest(&entries).max(*seen);
        render(
            Some(&name),
            &marks,
            &entries,
            &claims,
            latest(&fresh, NEWS_SHOWN),
            now,
            envai_on_path(),
        )
    }

    /// The session of the agent this seat serves, when its hook or one of
    /// its calls named it on the server's mark; a seat no process holds is
    /// in the one it was told, if any.
    pub(super) fn session(&self) -> Option<String> {
        match self.pid {
            Some(pid) => self.board.marks().session_of(pid),
            None => self.told_session.clone(),
        }
    }

    /// The seat's claims and releases, for one call.
    pub fn claims(&self) -> Claims<'_> {
        Claims {
            board: &self.board,
            root: &self.root,
            pid: self.pid,
            name: self.name(),
            session: self.session(),
            marks: &self.marks,
        }
    }

    pub fn note(&self, text: &str, now: u64) -> Result<String> {
        let name = self.name();
        let note = Entry::note(&name, text, now)?.with_session(self.session().as_deref());
        self.board.append(&note, &self.root)?;
        Ok(format!(
            "{}\nNoted: every agent at this board sees it at its next look.",
            you_are(&name)
        ))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const MIN: u64 = MICROS_PER_MINUTE;

    pub(in crate::board) struct Repo {
        pub dir: tempfile::TempDir,
        pub root: PathBuf,
    }

    impl Repo {
        pub fn new() -> Repo {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("repo");
            std::fs::create_dir_all(&root).unwrap();
            Repo { dir, root }
        }
        pub fn board(&self) -> Board {
            Board::new(&self.dir.path().join("boards"), &self.root)
        }
        pub fn served(&self, pid: u32) -> Seat {
            Seat::served(self.board(), self.root.clone(), pid)
        }
        pub fn named(&self, name: &str) -> Seat {
            Seat::named(self.board(), self.root.clone(), name)
        }
    }

    /// A subagent is the first of its session to claim in a repository of
    /// the folder: the server's calls, noted on the main seat, keep that
    /// board's mark alive, so the session's claims there do not lapse.
    #[test]
    fn a_call_keeps_alive_the_mark_a_subagent_made_at_a_repositorys_board() {
        let (_dir, root, board) = super::super::across::tests::folder();
        let own = std::process::id();
        let seat = Seat::served(board.clone(), root.clone(), own);
        seat.sit("claude", MIN).unwrap();
        let helper = seat.helper("abc");
        helper
            .claims()
            .claim(&["one/src/a.rs".to_owned()], "", Some(480), MIN)
            .unwrap();
        seat.claims()
            .claim(&["one/src/b.rs".to_owned()], "", Some(480), MIN)
            .unwrap();
        let one = board.sibling(&root.join("one")).marks();
        let called_at = |marks: &super::super::marks::Marks| {
            let found = marks.called().into_iter().find(|(mark, _)| mark.pid == own);
            found
                .map(|(_, at)| at)
                .expect("a mark of the session at one's board")
        };
        let mark = std::fs::read_dir(
            board
                .sibling(&root.join("one"))
                .dir()
                .join(super::super::marks::PRESENT_DIR),
        )
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1);
        std::fs::File::options()
            .write(true)
            .open(&mark)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(called_at(&one) < MIN, "set back");
        seat.called(10 * MIN);
        assert!(called_at(&one) > MIN, "touched by the main seat's call");
        drop(helper);
        assert!(
            one.present().iter().any(|mark| mark.pid == own),
            "the subagent's seat gone, the session's mark stays"
        );
    }

    const SESSION: &str = "01a280fc-a39e-72e1-9253-51bb094e2c6b";

    /// The sessions of the entries on `repo`'s board, oldest first.
    fn sessions(repo: &Repo) -> Vec<Option<String>> {
        repo.board()
            .entries()
            .into_iter()
            .map(|e| e.session)
            .collect()
    }

    /// Claims, notes and releases under `seat`, one each.
    fn claim_note_release(seat: &Seat) {
        let files = ["src/a.rs".to_owned()];
        seat.claims().claim(&files, "", Some(5), MIN).unwrap();
        seat.note("n", MIN + 1).unwrap();
        seat.claims().release(&files, MIN + 2).unwrap();
    }

    #[test]
    fn a_seat_no_process_holds_writes_the_session_it_was_told_on_each_entry() {
        let repo = Repo::new();
        claim_note_release(&repo.named("codex-x").in_session(Some(SESSION)));
        assert_eq!(sessions(&repo), vec![Some(SESSION.to_owned()); 3]);
        let held = repo.named("codex-y").in_session(Some(SESSION));
        held.claims()
            .claim(&["src/b.rs".to_owned()], "", Some(5), 3 * MIN)
            .unwrap();
        let shown = repo.named("other").look(3 * MIN);
        assert!(
            shown.contains("src/b.rs · codex-y · session 01a280fc"),
            "{shown}"
        );
    }

    #[test]
    fn a_seat_told_no_session_or_one_that_is_not_plain_writes_none() {
        for told in [None, Some(""), Some("../x"), Some("a b"), Some("a\nb")] {
            let repo = Repo::new();
            claim_note_release(&repo.named("codex-x").in_session(told));
            assert_eq!(sessions(&repo), vec![None; 3], "{told:?}");
            let written = std::fs::read_to_string(repo.board().dir().join("board.jsonl")).unwrap();
            assert!(!written.contains("session"), "never written: {written}");
        }
        let repo = Repo::new();
        claim_note_release(&repo.named("aider"));
        assert_eq!(sessions(&repo), vec![None; 3], "never told");
    }

    #[test]
    fn a_served_seat_keeps_the_session_of_its_mark_whatever_it_is_told() {
        let repo = Repo::new();
        let own = std::process::id();
        let seat = repo.served(own).in_session(Some(SESSION));
        seat.sit("claude-code", MIN).unwrap();
        claim_note_release(&seat);
        assert_eq!(sessions(&repo), vec![None; 3], "no session on its mark yet");
        seat.name_session("0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f");
        seat.note("named", 2 * MIN).unwrap();
        assert_eq!(
            sessions(&repo).last().cloned().flatten().as_deref(),
            Some("0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f"),
            "the mark's, not the one told"
        );
    }

    #[test]
    fn a_served_seat_is_named_after_its_tool_and_process_and_is_seen_while_it_runs() {
        let repo = Repo::new();
        let own = std::process::id();
        let seat = repo.served(own);
        assert_eq!(seat.name(), format!("agent {own}"), "before the handshake");
        seat.sit("gemini cli", 5).unwrap();
        assert_eq!(seat.name(), format!("geminicli {own}"));
        seat.sit("codex", 6).unwrap();
        assert_eq!(seat.name(), format!("geminicli {own}"), "named once");
        let other = repo.named("codex 1");
        assert!(
            other
                .look(10 * MIN)
                .contains(&format!("At the board now: geminicli {own}"))
        );
        assert!(
            seat.look(10 * MIN)
                .contains("Nobody else is at the board now."),
            "not itself"
        );
        drop(seat);
        assert!(other.look(11 * MIN).contains("Nobody else"), "it left");
        let blank = repo.served(own);
        blank.sit("  ", 1).unwrap();
        assert_eq!(blank.name(), format!("agent {own}"));
        let odd = repo.served(own);
        odd.sit("a\"b\u{7}c", 1).unwrap();
        assert_eq!(
            odd.name(),
            format!("abc {own}"),
            "a name the hook can read back"
        );
        assert_eq!(
            crate::board::reader_in(&you_are(&odd.name())),
            Some(odd.name().as_str())
        );
        assert_eq!(
            Seat::new(repo.board(), repo.root.clone(), None).name(),
            "agent"
        );
        repo.named("x").sit("codex", 1).unwrap();
    }

    #[test]
    fn a_look_shows_what_others_wrote_since_the_last_one_and_the_first_reaches_a_day_back() {
        let repo = Repo::new();
        let (me, them) = (repo.named("me"), repo.named("them"));
        let day = 24 * 60 * MIN;
        let now = 10 * day;
        them.note("too old", now - day - MIN).unwrap();
        them.note("yesterday evening", now - day + MIN).unwrap();
        me.note("my own", now - MIN).unwrap();
        let first = me.look(now);
        assert!(first.contains("yesterday evening"), "{first}");
        assert!(!first.contains("too old"));
        assert!(!first.contains("my own"));
        assert!(first.contains("Nothing new") || first.contains("New:"));
        assert!(
            me.look(now + 1).contains("Nothing new on the board."),
            "seen"
        );
        them.note("a fresh one", now + 2).unwrap();
        let next = me.look(now + 3);
        assert!(
            next.contains("a fresh one") && !next.contains("yesterday"),
            "{next}"
        );
        for n in 0..NEWS_SHOWN + 3 {
            them.note(&format!("burst {n:02}"), now + 10 + n as u64)
                .unwrap();
        }
        let burst = me.look(now + 100);
        assert!(
            !burst.contains("burst 02")
                && burst.contains("burst 03")
                && burst.contains(&format!("burst {:02}", NEWS_SHOWN + 2)),
            "{burst}"
        );
    }
}
