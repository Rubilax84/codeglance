//! A claim of a session that went silent ends: an agent whose client has
//! no `SessionEnd` (Antigravity's hooks have none) never releases, and its
//! server may run long after the work. A claim ends `LAPSE_AFTER` after the
//! last sign of life of the process that holds it - a call to its server
//! (the mark's modification time, `Marks::touch`), or an entry it or its
//! subagents wrote - when that is sooner than its own time. Nothing is
//! written: the board's file keeps what was written, and a session that
//! speaks again before its claim ran out is heard again by the next look.
//!
//! A claim without a process (a command-line seat's), whose process has
//! no mark on the board, or whose mark does not say it is touched (a
//! server of 0.10 and before never touches it, so its age says nothing)
//! has only its time and its process's life to end it.

use super::entry::{Entry, Kind};
use super::marks::Marks;
use super::view::{MICROS_PER_MINUTE, last_seen};
use std::collections::HashMap;

/// How long after its holder was last seen a claim ends. More than the
/// hour in which an edit renews a claim of the edit hook, which a session
/// that edits and calls nothing leaves between its entries.
pub const LAPSE_AFTER: u64 = 90 * MICROS_PER_MINUTE;

/// `entries` with each claim cut short at the time its holder's silence
/// ended it, the holders found on `marks`.
pub(super) fn lapsed(entries: Vec<Entry>, marks: &Marks) -> Vec<Entry> {
    if !entries.iter().any(held_by_a_process) {
        return entries;
    }
    let seen: HashMap<u32, u64> = marks
        .called()
        .iter()
        .filter(|(mark, _)| mark.touched)
        .map(|(mark, called)| (mark.pid, last_seen(mark, &entries).max(*called)))
        .collect();
    cut(entries, |pid| seen.get(&pid).copied())
}

fn held_by_a_process(entry: &Entry) -> bool {
    entry.kind == Kind::Claim && entry.pid.is_some()
}

/// Each claim of a process `seen_at` knows ends no later than `LAPSE_AFTER`
/// after the process was seen, nor sooner than it was claimed.
fn cut(entries: Vec<Entry>, seen_at: impl Fn(u32) -> Option<u64>) -> Vec<Entry> {
    entries
        .into_iter()
        .map(|entry| {
            let lapse = held_by_a_process(&entry)
                .then(|| seen_at(entry.pid?))
                .flatten()
                .map(|seen| seen.max(entry.at) + LAPSE_AFTER);
            match (entry.until, lapse) {
                (Some(until), Some(lapse)) if lapse < until => Entry {
                    until: Some(lapse),
                    ..entry
                },
                _ => entry,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = MICROS_PER_MINUTE;

    fn claim(by: &str, pid: Option<u32>, at: u64, until: u64) -> Entry {
        Entry::claim(by, vec!["a.rs".into()], "", at, until, pid).unwrap()
    }

    fn untils(entries: Vec<Entry>) -> Vec<Option<u64>> {
        entries.into_iter().map(|entry| entry.until).collect()
    }

    #[test]
    fn a_claim_ends_lapse_after_its_holder_was_last_seen_when_that_is_sooner() {
        let entries = vec![claim("agy 7", Some(7), 10 * MIN, 130 * MIN)];
        let cut_short = cut(entries.clone(), |_| Some(20 * MIN));
        assert_eq!(untils(cut_short), [Some(20 * MIN + LAPSE_AFTER)]);
        let later = cut(entries, |_| Some(100 * MIN));
        assert_eq!(untils(later), [Some(130 * MIN)], "its own time was sooner");
    }

    #[test]
    fn a_holder_not_seen_since_the_claim_lapses_from_the_claim() {
        let entries = vec![claim("agy 7", Some(7), 50 * MIN, 600 * MIN)];
        let cut_short = cut(entries, |_| Some(5 * MIN));
        assert_eq!(untils(cut_short), [Some(50 * MIN + LAPSE_AFTER)]);
    }

    #[test]
    fn a_claim_without_a_process_or_a_mark_and_what_is_no_claim_keep_their_time() {
        let note = Entry::note("agy 7", "hi", 5 * MIN).unwrap();
        let entries = vec![
            claim("cli", None, 1, 99 * MIN),
            claim("agy 8", Some(8), 1, 99 * MIN),
            note.clone(),
            Entry::release("agy 7", vec![], 6 * MIN),
        ];
        let kept = cut(entries.clone(), |pid| (pid == 7).then_some(0));
        assert_eq!(kept, entries);
    }

    #[test]
    fn a_claim_that_ran_out_stays_as_it_was() {
        let entries = vec![claim("agy 7", Some(7), 0, 10 * MIN)];
        assert_eq!(untils(cut(entries, |_| Some(0))), [Some(10 * MIN)]);
    }
}
