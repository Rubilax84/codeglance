//! A search across every session of a project, not only the latest: what
//! was decided a month ago is found by its words, scored over every
//! session so a word rare in the project counts as rare. Each session's
//! words are kept (`terms`), so only a transcript that changed is read; one
//! never indexed is read within the search's budget, the latest first, and
//! the answer says how many are left for the next one.

use super::terms::{SessionTerms, Stamp};
use super::{Recall, Session, asked, bag, best, render, session_name};
use crate::lexical::{Bag, query_terms, scores};
use crate::transcript::{self, Entry};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One session of the search: its words, and its entries once read.
struct Indexed {
    path: PathBuf,
    bags: Vec<Bag>,
    read: Option<Session>,
}

impl Recall {
    /// The entries closest to `query` across the transcripts at `paths`,
    /// the latest first: the first `recent` are read whatever the time,
    /// the rest while `budget` lasts.
    pub fn search_project(
        &self,
        paths: &[PathBuf],
        recent: usize,
        query: &str,
        limit: usize,
        budget: Duration,
    ) -> Result<String> {
        let query = asked(query)?;
        let deadline = Instant::now() + budget;
        let mut sessions = Vec::new();
        let mut left = 0;
        for (index, path) in paths.iter().enumerate() {
            match self.indexed(path, index < recent || Instant::now() < deadline) {
                Some(session) => sessions.push(session),
                None if transcript::allowed(path).is_ok() => left += 1,
                None => {}
            }
        }
        let docs: Vec<&Bag> = sessions.iter().flat_map(|s| s.bags.iter()).collect();
        let picks: Vec<(usize, usize)> = best(&scores(&query_terms(query), &docs), limit)
            .into_iter()
            .map(|at| located(&sessions, at))
            .collect();
        for &(at, _) in &picks {
            read(&mut sessions[at]);
        }
        let found: Vec<(&Session, &Entry)> = picks
            .iter()
            .filter_map(|&(at, entry)| pick(&sessions[at], entry))
            .collect();
        let mut answer = render::hits_across(&found, sessions.len());
        if left > 0 {
            answer.push_str(&format!(
                "\n{left} older sessions are not indexed yet: the next search reads more of them"
            ));
        }
        Ok(answer)
    }

    /// The session at `path` with its words: kept ones when the transcript
    /// has not changed, else read now if `may_read`; `None` otherwise, and
    /// for a transcript it may not read.
    fn indexed(&self, path: &Path, may_read: bool) -> Option<Indexed> {
        let path = transcript::allowed(path).ok()?;
        let stamp = Stamp::of(&path)?;
        let store = SessionTerms::new(&self.sessions, &session_name(&path));
        if let Some(bags) = store.load(stamp) {
            return Some(Indexed {
                path,
                bags,
                read: None,
            });
        }
        if !may_read {
            return None;
        }
        let session = Session::read(&path).ok()?;
        let bags: Vec<Bag> = session.entries.iter().map(|e| bag(&e.text)).collect();
        store.save(stamp, &bags);
        Some(Indexed {
            path,
            bags,
            read: Some(session),
        })
    }
}

/// The session and entry of the `at`-th entry counted over all sessions.
fn located(sessions: &[Indexed], mut at: usize) -> (usize, usize) {
    for (index, session) in sessions.iter().enumerate() {
        if at < session.bags.len() {
            return (index, at);
        }
        at -= session.bags.len();
    }
    unreachable!("a score is counted for every entry of the sessions")
}

/// Reads the session's entries if they were not read yet.
fn read(indexed: &mut Indexed) {
    if indexed.read.is_none() {
        indexed.read = Session::read(&indexed.path).ok();
    }
}

/// The session's `entry`-th entry, `None` when the session could not be
/// read or its transcript no longer has that entry.
fn pick(indexed: &Indexed, entry: usize) -> Option<(&Session, &Entry)> {
    let session = indexed.read.as_ref()?;
    Some((session, session.entries.get(entry)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::EntryKind;

    fn entry(number: usize, text: &str) -> Entry {
        Entry {
            number,
            time: "2026-12-04 10:00".into(),
            kind: EntryKind::User,
            text: text.into(),
        }
    }

    fn unread(bags: usize) -> Indexed {
        Indexed {
            path: PathBuf::from("/nowhere/s.jsonl"),
            bags: vec![Bag::default(); bags],
            read: None,
        }
    }

    #[test]
    fn an_entry_the_transcript_no_longer_has_or_an_unreadable_session_is_left_out() {
        let indexed = Indexed {
            read: Some(Session {
                path: PathBuf::from("/nowhere/s1.jsonl"),
                name: "s1".into(),
                entries: vec![entry(1, "kept")],
            }),
            ..unread(6)
        };
        assert_eq!(pick(&indexed, 0).unwrap().1, &entry(1, "kept"));
        assert!(pick(&indexed, 5).is_none());
        let mut unreadable = unread(1);
        read(&mut unreadable);
        assert!(pick(&unreadable, 0).is_none());
    }

    #[test]
    fn an_entry_counted_over_all_sessions_is_found_in_its_own() {
        let sessions = [unread(2), unread(0), unread(3)];
        assert_eq!(located(&sessions, 0), (0, 0));
        assert_eq!(located(&sessions, 1), (0, 1));
        assert_eq!(located(&sessions, 2), (2, 0));
        assert_eq!(located(&sessions, 4), (2, 2));
    }
}
