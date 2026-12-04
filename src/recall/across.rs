//! A search across every session of a project, not only the latest: what
//! was decided a month ago is found by its words. The latest sessions are
//! ranked whole, by words and meaning, as before; from the older ones the
//! entries that share the most words with the question join them, scored
//! over every session so a word rare in the project counts as rare. Each
//! session's words are kept (`terms`), so only a transcript that changed
//! is read; one never indexed is read within the search's budget, the
//! latest first, and the answer says how many are left for the next one.

use super::terms::{SessionTerms, Stamp};
use super::{Recall, Session, asked, render, session_name};
use crate::lexical::{Bag, query_terms, scores};
use crate::transcript::{self, Entry};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// How many entries of the older sessions join the latest ones: the best
/// by their words, for the meaning to rank.
pub const OLDER_CANDIDATES: usize = 200;

/// One session of the search: its words, and its entries once read.
struct Indexed {
    path: PathBuf,
    bags: Vec<Bag>,
    read: Option<Session>,
}

impl Recall {
    /// The entries closest to `query` across the transcripts at `paths`,
    /// the latest first: the first `recent` whole, the rest by their words.
    pub fn search_project(
        &self,
        paths: &[PathBuf],
        recent: usize,
        query: &str,
        limit: usize,
    ) -> Result<String> {
        let query = asked(query)?;
        let deadline = Instant::now() + self.budget;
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
        let words = scores(&query_terms(query), &docs);
        let chosen = choose(&sessions, &words, recent.min(sessions.len()));
        let groups: Vec<(Session, Vec<f32>)> = chosen
            .into_iter()
            .filter_map(|(at, picks)| group(&mut sessions[at], &picks))
            .collect();
        let refs: Vec<(&str, &[Entry])> = groups
            .iter()
            .map(|(session, _)| (session.name.as_str(), session.entries.as_slice()))
            .collect();
        let group_words: Vec<f32> = groups.iter().flat_map(|(_, w)| w.iter().copied()).collect();
        let found: Vec<(&Session, &Entry)> = self
            .fused(&refs, &group_words, query, limit)
            .into_iter()
            .map(|(at, entry)| (&groups[at].0, entry))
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
        let bags: Vec<Bag> = session
            .entries
            .iter()
            .map(|e| Bag::of_text(&e.text))
            .collect();
        store.save(stamp, &bags);
        Some(Indexed {
            path,
            bags,
            read: Some(session),
        })
    }
}

/// For each session that has any: the indexes of its entries to rank, with
/// their word scores. Every entry of the first `recent`; of the rest, the
/// `OLDER_CANDIDATES` best by words, none without a word of the question.
fn choose(sessions: &[Indexed], words: &[f32], recent: usize) -> Vec<(usize, Vec<(usize, f32)>)> {
    let mut start = 0;
    let mut chosen: Vec<(usize, Vec<(usize, f32)>)> = Vec::new();
    let mut older: Vec<(f32, usize, usize)> = Vec::new();
    for (at, session) in sessions.iter().enumerate() {
        let scored = &words[start..start + session.bags.len()];
        start += session.bags.len();
        match at < recent {
            true => chosen.push((at, scored.iter().copied().enumerate().collect())),
            false => older.extend(
                scored
                    .iter()
                    .enumerate()
                    .filter(|(_, score)| **score > 0.0)
                    .map(|(entry, score)| (*score, at, entry)),
            ),
        }
    }
    older.sort_by(|a, b| b.0.total_cmp(&a.0));
    older.truncate(OLDER_CANDIDATES);
    older.sort_by_key(|(_, at, entry)| (*at, *entry));
    for (score, at, entry) in older {
        match chosen.last_mut() {
            Some((last, picks)) if *last == at => picks.push((entry, score)),
            _ => chosen.push((at, vec![(entry, score)])),
        }
    }
    chosen
}

/// The picked entries of a session, read now if they were not, with their
/// word scores; an entry the transcript no longer has is left out.
fn group(indexed: &mut Indexed, picks: &[(usize, f32)]) -> Option<(Session, Vec<f32>)> {
    if indexed.read.is_none() {
        indexed.read = Session::read(&indexed.path).ok();
    }
    let session = indexed.read.as_ref()?;
    let (entries, words): (Vec<Entry>, Vec<f32>) = picks
        .iter()
        .filter_map(|&(entry, score)| Some((session.entries.get(entry)?.clone(), score)))
        .unzip();
    (!entries.is_empty()).then(|| {
        (
            Session {
                path: session.path.clone(),
                name: session.name.clone(),
                entries,
            },
            words,
        )
    })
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

    #[test]
    fn an_entry_the_transcript_no_longer_has_is_left_out() {
        let mut indexed = Indexed {
            path: PathBuf::from("/nowhere/s1.jsonl"),
            bags: vec![Bag::default(); 6],
            read: Some(Session {
                path: PathBuf::from("/nowhere/s1.jsonl"),
                name: "s1".into(),
                entries: vec![entry(1, "kept")],
            }),
        };
        let (session, words) = group(&mut indexed, &[(0, 1.5), (5, 2.0)]).unwrap();
        assert_eq!(session.entries, [entry(1, "kept")]);
        assert_eq!(words, [1.5]);
        assert!(group(&mut indexed, &[(5, 2.0)]).is_none());
        let mut unreadable = Indexed {
            path: PathBuf::from("/nowhere/s2.jsonl"),
            bags: vec![Bag::default()],
            read: None,
        };
        assert!(group(&mut unreadable, &[(0, 1.0)]).is_none());
    }

    #[test]
    fn the_latest_are_chosen_whole_and_the_older_by_their_best_words() {
        let session = |bags: usize| Indexed {
            path: PathBuf::new(),
            bags: vec![Bag::default(); bags],
            read: None,
        };
        let sessions = [session(2), session(3), session(2)];
        let words = [0.0, 0.5, 0.0, 0.9, 0.2, 0.0, 0.4];
        assert_eq!(
            choose(&sessions, &words, 1),
            vec![
                (0, vec![(0, 0.0), (1, 0.5)]),
                (1, vec![(1, 0.9), (2, 0.2)]),
                (2, vec![(1, 0.4)]),
            ]
        );
        assert_eq!(choose(&sessions, &[0.0; 7], 0), vec![]);
    }
}
