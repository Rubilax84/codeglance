//! The line an agent gets when another session holds the file it is about
//! to edit: who, since when and why, once for each claim. Only a claim of
//! the whole file (or of a folder holding it) is said here; whether an edit
//! meets a claimed symbol shows only once the edit is made, and the
//! `PostToolUse` news says that. What is said here is kept as told there
//! too, so the news does not say it again.

use crate::board::{Entry, Hit, Item, ORIENTATION, alive, open_claims, since};
use crate::hook::board_memory::Memory;
use crate::hook::board_news::{TOLD_FILE, told_mark};
use crate::hook::own_claims::Own;

/// The most characters of a claim's why said.
const WHY_CHARS: usize = 200;

/// The line for the others' open claims on `file` among `entries` that
/// the context of `told` was not told of yet; `None` when there are none.
pub fn line(entries: &[Entry], file: &str, own: &Own, told: &Memory, now: u64) -> Option<String> {
    let claims: Vec<Entry> = open_claims(entries, now, alive)
        .into_iter()
        .filter(|claim| !own.holds(claim))
        .collect();
    let known = told.read(TOLD_FILE).unwrap_or_default();
    let mut marks: Vec<String> = Vec::new();
    let mut said: Vec<String> = Vec::new();
    for claim in &claims {
        for item in &claim.files {
            let named = Item::of(item);
            let mark = told_mark(claim, item);
            if named.symbol.is_some()
                || !named.covers(file)
                || known.lines().any(|line| line == mark)
            {
                continue;
            }
            let hit = Hit {
                claim,
                item,
                found: true,
            };
            said.push(format!(
                "{} ago, {}",
                since(claim.at, now),
                hit.line(WHY_CHARS)
            ));
            marks.push(mark);
        }
    }
    if said.is_empty() {
        return None;
    }
    told.append(TOLD_FILE, &marks);
    Some(format!(
        "Another agent holds this file on the board: {}. Your edit goes ahead; agree with \
         them (a note on the board) before going on, or leave the file. {ORIENTATION}",
        said.join("; ")
    ))
}
