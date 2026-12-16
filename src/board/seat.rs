//! One agent at the board: what it reads and writes there, under one name.
//! The MCP server holds a seat for the session it serves: its name is the
//! agent's tool and the server's process, its claims end with the process,
//! and it remembers what it has shown. The command line takes a seat under
//! the name it is given and shows the latest day.

use super::across::{Place, Released, places};
use super::entry::{Entry, claimed};
use super::presence::{MarkGuard, alive};
use super::recall::envai_on_path;
use super::store::Board;
use super::view::{
    MICROS_PER_MINUTE, claims_of, holds_claim, latest, look_since, newest, news, open_claims,
    render, shown, you_are,
};
use crate::shown::echoed;
use anyhow::Result;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// The most entries one look shows: the newest.
pub const NEWS_SHOWN: usize = 10;
/// How long a claim holds when no time is given, and the longest it may.
pub const CLAIM_MINUTES: u64 = 120;
pub const CLAIM_MAX_MINUTES: u64 = 8 * 60;
/// As much of a subagent's id as its seat's name shows.
const HELPER_CHARS: usize = 8;
/// Where a subagent's seat name continues its session's.
const HELPER_MARK: &str = " / ";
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
    /// repository of a folder it claimed in, gone when the seat is.
    marks: Mutex<Vec<(Board, MarkGuard)>>,
    /// When the server was last noted as called, in microseconds.
    called: AtomicU64,
}

/// What a claim answers when no other agent holds any of its files.
const NOBODY_ELSE: &str = "\nNo other agent holds them: nothing to tell the user.";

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
        let seat = Seat::new(self.board.clone(), self.root.clone(), self.pid);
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
            marks: Mutex::new(Vec::new()),
            called: AtomicU64::new(0),
        }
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

    /// Marks the process at the board of `place` when it is a repository's
    /// of a folder it works in: the agent that claimed there is at that
    /// board too, under its session's name, whichever seat of it claimed.
    fn enter(&self, place: &Place, now: u64) {
        let (Some(pid), Some(_)) = (self.pid, &place.label) else {
            return;
        };
        if place
            .board
            .marks()
            .present()
            .iter()
            .any(|mark| mark.pid == pid)
        {
            return;
        }
        let name = self.name();
        let session = name.split(HELPER_MARK).next().unwrap_or(&name);
        if let Ok(mark) = place.board.enter(session, pid, now, &place.root) {
            let mut marks = self.marks.lock().unwrap_or_else(|e| e.into_inner());
            marks.push((place.board.clone(), mark));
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
        let entries = self.board.entries();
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
    /// its calls named it on the server's mark; a seat no process holds has
    /// none.
    fn session(&self) -> Option<String> {
        self.board.marks().session_of(self.pid?)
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

    /// Claims `given` for `minutes` (`CLAIM_MINUTES` when none, at most
    /// `CLAIM_MAX_MINUTES`); the answer names who else holds any of them.
    /// In a folder of repositories each file is claimed on the board of
    /// its own repository.
    pub fn claim(
        &self,
        given: &[String],
        why: &str,
        minutes: Option<u64>,
        now: u64,
    ) -> Result<String> {
        let name = self.name();
        let files = claimed(&self.root, given)?;
        let minutes = minutes.unwrap_or(CLAIM_MINUTES).clamp(1, CLAIM_MAX_MINUTES);
        let until = now + minutes * MICROS_PER_MINUTE;
        let places = places(&self.board, &self.root, files.clone(), false);
        let mut held: Vec<String> = Vec::new();
        for place in &places {
            held.extend(self.claim_at(place, &name, why, (now, until))?);
        }
        let mut answer = format!(
            "{}\nClaimed {} for {minutes} min; it ends sooner if you release it{}.",
            you_are(&name),
            files.join(", "),
            match self.pid {
                Some(_) => " or your session ends",
                None => "",
            }
        );
        // Said either way: told only "Claimed", a model has reported its own
        // claim to the user as files someone holds.
        if held.is_empty() {
            answer.push_str(NOBODY_ELSE);
        } else {
            answer.push_str(&format!(
                "\n{}. Agree with them before changing these, or wait.",
                held.join("; ")
            ));
        }
        Ok(answer)
    }

    /// Writes the claim of the files of `place` on its board, from `now`
    /// to `until`; the lines about the others who hold any of them.
    fn claim_at(
        &self,
        place: &Place,
        name: &str,
        why: &str,
        (now, until): (u64, u64),
    ) -> Result<Vec<String>> {
        let claims = open_claims(&place.board.entries(), now, alive);
        let mut held: Vec<String> = Vec::new();
        for file in &place.files {
            for claim in claims_of(&claims, file, Some(name)) {
                held.push(format!(
                    "{} is claimed by {} too",
                    place.shown(file),
                    shown(&claim.by)
                ));
            }
        }
        let entry = Entry::claim(name, place.files.clone(), why, now, until, self.pid)?
            .with_session(self.session().as_deref());
        place.board.append(&entry, &place.root)?;
        self.enter(place, now);
        Ok(held)
    }

    /// Releases the seat's claims of `given`, of all of them when empty;
    /// what it holds no claim of is said so, and nothing is written for it.
    /// In a folder of repositories, on the board of each repository, and
    /// the answer says what was released where.
    pub fn release(&self, given: &[String], now: u64) -> Result<String> {
        let name = self.name();
        let files = claimed(&self.root, given)?;
        let places = places(&self.board, &self.root, files.clone(), files.is_empty());
        let mut answer = you_are(&name);
        let many = places.len() > 1;
        let mut said = false;
        for place in &places {
            let released = self.release_at(place, &name, now)?;
            for line in released.lines(many.then(|| place.label_in(&self.root)).as_deref()) {
                answer.push('\n');
                answer.push_str(&line);
                said = true;
            }
        }
        if !said {
            answer.push_str("\nYou hold no claims: nothing released.");
        }
        Ok(answer)
    }

    /// Ends the seat's claims of the files of `place` on its board.
    fn release_at(&self, place: &Place, name: &str, now: u64) -> Result<Released> {
        let claims = open_claims(&place.board.entries(), now, alive);
        let (held, unheld): (Vec<String>, Vec<String>) = place
            .files
            .iter()
            .cloned()
            .partition(|file| holds_claim(&claims, name, file));
        let any_held = claims.iter().any(|claim| claim.by == name);
        let mut released = Released::default();
        match (held.is_empty(), unheld.is_empty()) {
            (true, true) if !any_held => {}
            (true, false) => {}
            _ => {
                let release =
                    Entry::release(name, held.clone(), now).with_session(self.session().as_deref());
                place.board.append(&release, &place.root)?;
                released.lines.push(match held.is_empty() {
                    true => "Released all your claims.".to_owned(),
                    false => format!("Released {}.", place.shown_all(&held)),
                });
            }
        }
        if !unheld.is_empty() {
            let unheld: Vec<String> = unheld
                .iter()
                .map(|file| echoed(&place.shown(file)))
                .collect();
            released.lines.push(format!(
                "You hold no claim of {}: nothing released for it.",
                unheld.join(", ")
            ));
        }
        Ok(released)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = MICROS_PER_MINUTE;

    struct Repo {
        dir: tempfile::TempDir,
        root: PathBuf,
    }

    impl Repo {
        fn new() -> Repo {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("repo");
            std::fs::create_dir_all(&root).unwrap();
            Repo { dir, root }
        }
        fn board(&self) -> Board {
            Board::new(&self.dir.path().join("boards"), &self.root)
        }
        fn served(&self, pid: u32) -> Seat {
            Seat::served(self.board(), self.root.clone(), pid)
        }
        fn named(&self, name: &str) -> Seat {
            Seat::named(self.board(), self.root.clone(), name)
        }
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

    /// A folder's claim and the claim of a file in it meet either way
    /// round, and on a disk that ignores case two spellings of one file
    /// are one claim.
    #[test]
    fn a_folder_s_claim_and_another_spelling_of_a_file_meet_the_claims_in_them() {
        let repo = Repo::new();
        std::fs::create_dir_all(repo.root.join("src")).unwrap();
        std::fs::write(repo.root.join("src/long.ts"), "").unwrap();
        let (me, them) = (repo.named("me"), repo.named("them"));
        let now = 100 * MIN;
        let claim =
            |seat: &Seat, name: &str| seat.claim(&[name.to_owned()], "", None, now).unwrap();
        let folder = claim(&them, "src");
        assert!(folder.contains("Claimed src/ for"), "{folder}");
        let file = claim(&me, "src/long.ts");
        assert!(
            file.contains("src/long.ts is claimed by them too"),
            "{file}"
        );
        assert!(!file.contains(NOBODY_ELSE.trim()), "{file}");
        let back = claim(&them, "./src/../src");
        assert!(back.contains("src/ is claimed by me too"), "{back}");
        if repo.root.join("SRC/LONG.TS").exists() {
            let other = claim(&them, "SRC/LONG.TS");
            assert!(other.contains("Claimed src/long.ts for"), "{other}");
            assert!(
                other.contains("src/long.ts is claimed by me too"),
                "{other}"
            );
        }
    }

    #[test]
    fn a_claim_holds_for_its_minutes_and_says_who_else_holds_the_same() {
        let repo = Repo::new();
        let (me, them) = (repo.named("me"), repo.named("them"));
        let now = 100 * MIN;
        let files = vec!["src/a.rs".to_owned()];
        let answer = them.claim(&files, "refactor", None, now).unwrap();
        assert!(
            answer.contains(&format!("Claimed src/a.rs for {CLAIM_MINUTES} min")),
            "{answer}"
        );
        assert!(!answer.contains("session ends"), "no process holds it");
        assert!(answer.ends_with(NOBODY_ELSE), "{answer}");
        let mine = me
            .claim(
                &[repo.root.join("src/a.rs").to_string_lossy().into_owned()],
                "",
                Some(10_000),
                now,
            )
            .unwrap();
        assert!(
            mine.contains(&format!("for {CLAIM_MAX_MINUTES} min")),
            "{mine}"
        );
        assert!(mine.contains("src/a.rs is claimed by them too"), "{mine}");
        let short = me.claim(&["b.rs".to_owned()], "", Some(0), now).unwrap();
        assert!(short.contains("for 1 min"), "{short}");
        assert!(
            me.claim(&["/elsewhere/x".to_owned()], "", None, now)
                .is_err()
        );
        assert!(me.claim(&[], "", None, now).is_err());
        let held = me.look(now + MIN / 2);
        assert!(
            held.contains("- src/a.rs · them · 2 h left · \"refactor\""),
            "{held}"
        );
        assert!(
            !me.look(now + (CLAIM_MINUTES + 1) * MIN)
                .contains("Claimed:\n- src/a.rs · them"),
            "it ran out"
        );
    }

    #[test]
    fn a_served_claim_ends_with_its_process_and_a_release_ends_it_sooner() {
        let repo = Repo::new();
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let seat = repo.served(child.id());
        let answer = seat.claim(&["a.rs".to_owned()], "", None, MIN).unwrap();
        assert!(answer.contains("or your session ends"), "{answer}");
        let other = repo.named("other");
        assert!(other.look(2 * MIN).contains("Claimed:"));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(
            !other.look(3 * MIN).contains("Claimed:"),
            "its process ended"
        );

        let me = repo.named("me");
        me.claim(&["x.rs".to_owned(), "y.rs".to_owned()], "", None, 4 * MIN)
            .unwrap();
        assert!(
            me.release(&["x.rs".to_owned()], 5 * MIN)
                .unwrap()
                .contains("Released x.rs.")
        );
        let after = other.look(6 * MIN);
        assert!(
            after.contains("Claimed:\n- y.rs · me"),
            "what was not released holds: {after}"
        );
        assert!(
            me.release(&[], 7 * MIN)
                .unwrap()
                .contains("Released all your claims.")
        );
        assert!(!other.look(8 * MIN).contains("Claimed:"));
        assert!(me.release(&["../x".to_owned()], 9 * MIN).is_err());
    }

    /// A release says which of the names given the seat held no claim of,
    /// and writes nothing for them; with none named and none held, it says
    /// that nothing was released.
    #[test]
    fn a_release_of_what_was_never_claimed_says_so() {
        let repo = Repo::new();
        let me = repo.named("me");
        let written = || repo.board().entries().len();
        let none = me.release(&[], MIN).unwrap();
        assert!(
            none.ends_with("You hold no claims: nothing released."),
            "{none}"
        );
        assert_eq!(written(), 0);
        repo.named("other")
            .claim(&["z.rs".to_owned()], "", None, MIN)
            .unwrap();
        me.claim(
            &["x.rs".to_owned(), "src/a.rs#Cart".to_owned()],
            "",
            None,
            MIN,
        )
        .unwrap();
        let before = written();
        let never = me.release(&["z.rs".to_owned()], 2 * MIN).unwrap();
        assert!(
            never.ends_with("You hold no claim of z.rs: nothing released for it."),
            "{never}"
        );
        assert!(!never.contains("Released"), "{never}");
        assert_eq!(written(), before, "nothing is written");
        let odd = me
            .release(&["never\nheld\u{202E}.rs".to_owned()], 2 * MIN)
            .unwrap();
        assert!(
            odd.ends_with(
                "You hold no claim of never\u{FFFD}held\u{FFFD}.rs: nothing released for it."
            ),
            "{odd}"
        );
        let mixed = me
            .release(&["x.rs".to_owned(), "y.rs".to_owned()], 3 * MIN)
            .unwrap();
        assert!(
            mixed.ends_with("Released x.rs.\nYou hold no claim of y.rs: nothing released for it."),
            "{mixed}"
        );
        let file = me.release(&["src/a.rs".to_owned()], 4 * MIN).unwrap();
        assert!(
            file.ends_with("Released src/a.rs."),
            "a file releases its symbols: {file}"
        );
        let again = me.release(&["x.rs".to_owned()], 5 * MIN).unwrap();
        assert!(again.contains("You hold no claim of x.rs"), "{again}");
        let all = me.release(&[], 6 * MIN).unwrap();
        assert!(
            all.ends_with("You hold no claims: nothing released."),
            "{all}"
        );
    }
}
