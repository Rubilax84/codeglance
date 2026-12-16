//! What one seat writes to the boards: claims and releases of files. In a
//! folder of repositories each file goes to the board of its own repository,
//! and the process is marked present at each board it claimed on.

use super::across::{Place, Released, places};
use super::entry::{Entry, claimed};
use super::presence::{MarkGuard, alive};
use super::seat::HELPER_MARK;
use super::store::Board;
use super::view::{MICROS_PER_MINUTE, claims_of, holds_claim, open_claims, shown, you_are};
use crate::shown::echoed;
use anyhow::Result;
use std::path::Path;
use std::sync::Mutex;

/// How long a claim holds when no time is given, and the longest it may.
pub const CLAIM_MINUTES: u64 = 120;
pub const CLAIM_MAX_MINUTES: u64 = 8 * 60;
/// What a claim answers when no other agent holds any of its files.
const NOBODY_ELSE: &str = "\nNo other agent holds them: nothing to tell the user.";

/// The claims and releases of one seat, borrowing what it holds: built by
/// `Seat::claims`, it lasts for the one call.
pub struct Claims<'a> {
    pub(super) board: &'a Board,
    pub(super) root: &'a Path,
    pub(super) pid: Option<u32>,
    /// The seat's name on the board.
    pub(super) name: String,
    /// The session its entries belong to, when the server's mark names one.
    pub(super) session: Option<String>,
    /// The seat's marks, where the board of a repository claimed in is added.
    pub(super) marks: &'a Mutex<Vec<(Board, MarkGuard)>>,
}

impl Claims<'_> {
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
        let name = self.name.as_str();
        let files = claimed(self.root, given)?;
        let minutes = minutes.unwrap_or(CLAIM_MINUTES).clamp(1, CLAIM_MAX_MINUTES);
        let until = now + minutes * MICROS_PER_MINUTE;
        let places = places(self.board, self.root, files.clone(), false);
        let mut held: Vec<String> = Vec::new();
        for place in &places {
            held.extend(self.claim_at(place, name, why, (now, until))?);
        }
        let mut answer = format!(
            "{}\nClaimed {} for {minutes} min; it ends sooner if you release it{}.",
            you_are(name),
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
            .with_session(self.session.as_deref());
        place.board.append(&entry, &place.root)?;
        self.enter(place, now);
        Ok(held)
    }

    /// Releases the seat's claims of `given`, of all of them when empty;
    /// what it holds no claim of is said so, and nothing is written for it.
    /// In a folder of repositories, on the board of each repository, and
    /// the answer says what was released where.
    pub fn release(&self, given: &[String], now: u64) -> Result<String> {
        let name = self.name.as_str();
        let files = claimed(self.root, given)?;
        let places = places(self.board, self.root, files.clone(), files.is_empty());
        let mut answer = you_are(name);
        let many = places.len() > 1;
        let mut said = false;
        for place in &places {
            let released = self.release_at(place, name, now)?;
            for line in released.lines(many.then(|| place.label_in(self.root)).as_deref()) {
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
                    Entry::release(name, held.clone(), now).with_session(self.session.as_deref());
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
        let session = self.name.split(HELPER_MARK).next().unwrap_or(&self.name);
        if let Ok(mark) = place.board.enter(session, pid, now, &place.root) {
            let mut marks = self.marks.lock().unwrap_or_else(|e| e.into_inner());
            marks.push((place.board.clone(), mark));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::seat::Seat;
    use super::super::seat::tests::Repo;
    use super::*;

    const MIN: u64 = MICROS_PER_MINUTE;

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
        let claim = |seat: &Seat, name: &str| {
            seat.claims()
                .claim(&[name.to_owned()], "", None, now)
                .unwrap()
        };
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
        let answer = them.claims().claim(&files, "refactor", None, now).unwrap();
        assert!(
            answer.contains(&format!("Claimed src/a.rs for {CLAIM_MINUTES} min")),
            "{answer}"
        );
        assert!(!answer.contains("session ends"), "no process holds it");
        assert!(answer.ends_with(NOBODY_ELSE), "{answer}");
        let mine = me
            .claims()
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
        let short = me
            .claims()
            .claim(&["b.rs".to_owned()], "", Some(0), now)
            .unwrap();
        assert!(short.contains("for 1 min"), "{short}");
        assert!(
            me.claims()
                .claim(&["/elsewhere/x".to_owned()], "", None, now)
                .is_err()
        );
        assert!(me.claims().claim(&[], "", None, now).is_err());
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
        let answer = seat
            .claims()
            .claim(&["a.rs".to_owned()], "", None, MIN)
            .unwrap();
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
        me.claims()
            .claim(&["x.rs".to_owned(), "y.rs".to_owned()], "", None, 4 * MIN)
            .unwrap();
        assert!(
            me.claims()
                .release(&["x.rs".to_owned()], 5 * MIN)
                .unwrap()
                .contains("Released x.rs.")
        );
        let after = other.look(6 * MIN);
        assert!(
            after.contains("Claimed:\n- y.rs · me"),
            "what was not released holds: {after}"
        );
        assert!(
            me.claims()
                .release(&[], 7 * MIN)
                .unwrap()
                .contains("Released all your claims.")
        );
        assert!(!other.look(8 * MIN).contains("Claimed:"));
        assert!(me.claims().release(&["../x".to_owned()], 9 * MIN).is_err());
    }

    /// A release says which of the names given the seat held no claim of,
    /// and writes nothing for them; with none named and none held, it says
    /// that nothing was released.
    #[test]
    fn a_release_of_what_was_never_claimed_says_so() {
        let repo = Repo::new();
        let me = repo.named("me");
        let written = || repo.board().entries().len();
        let none = me.claims().release(&[], MIN).unwrap();
        assert!(
            none.ends_with("You hold no claims: nothing released."),
            "{none}"
        );
        assert_eq!(written(), 0);
        repo.named("other")
            .claims()
            .claim(&["z.rs".to_owned()], "", None, MIN)
            .unwrap();
        me.claims()
            .claim(
                &["x.rs".to_owned(), "src/a.rs#Cart".to_owned()],
                "",
                None,
                MIN,
            )
            .unwrap();
        let before = written();
        let never = me.claims().release(&["z.rs".to_owned()], 2 * MIN).unwrap();
        assert!(
            never.ends_with("You hold no claim of z.rs: nothing released for it."),
            "{never}"
        );
        assert!(!never.contains("Released"), "{never}");
        assert_eq!(written(), before, "nothing is written");
        let odd = me
            .claims()
            .release(&["never\nheld\u{202E}.rs".to_owned()], 2 * MIN)
            .unwrap();
        assert!(
            odd.ends_with(
                "You hold no claim of never\u{FFFD}held\u{FFFD}.rs: nothing released for it."
            ),
            "{odd}"
        );
        let mixed = me
            .claims()
            .release(&["x.rs".to_owned(), "y.rs".to_owned()], 3 * MIN)
            .unwrap();
        assert!(
            mixed.ends_with("Released x.rs.\nYou hold no claim of y.rs: nothing released for it."),
            "{mixed}"
        );
        let file = me
            .claims()
            .release(&["src/a.rs".to_owned()], 4 * MIN)
            .unwrap();
        assert!(
            file.ends_with("Released src/a.rs."),
            "a file releases its symbols: {file}"
        );
        let again = me.claims().release(&["x.rs".to_owned()], 5 * MIN).unwrap();
        assert!(again.contains("You hold no claim of x.rs"), "{again}");
        let all = me.claims().release(&[], 6 * MIN).unwrap();
        assert!(
            all.ends_with("You hold no claims: nothing released."),
            "{all}"
        );
    }
}
