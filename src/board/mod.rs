//! A board every agent working in one repository shares, whatever its tool
//! or model: who is at it now, which files or tasks each claimed, and the
//! notes they leave for each other. Local files under the home directory,
//! one folder per repository; what agents wrote is all it keeps, and what
//! one agent wrote reaches another for orientation only.
//!
//! `entry` is one line of it, `store` the files, `presence` who is there
//! and `marks` their files, `session` the conversation a seat or an entry
//! belongs to, `view` what a reader is shown and `recall` where it finds
//! why, `seat` one agent reading and writing under its name, and `seats`
//! with `callers` the seats of one session and of each of its subagents.
//! `item` is one thing a claim names (a file, a folder, a task,
//! `path#Symbol`) and `claim_path` how a path in one is spelled,
//! `overlap` whether a claim meets a change, `symbols` where a symbol
//! stands now and `hits` the others' claims a change meets; `turn` lets
//! the board's writers write one at a time.

mod across;
mod callers;
mod claim_path;
mod claims;
mod entry;
mod folder_look;
mod hits;
mod item;
mod lapse;
mod marks;
mod overlap;
mod presence;
mod recall;
mod seat;
mod seats;
mod session;
mod store;
mod symbols;
mod turn;
mod view;

pub use callers::Callers;
pub use claims::{CLAIM_MAX_MINUTES, CLAIM_MINUTES, Claims};
pub use entry::{CLAIMED_MAX, Entry, Kind, NOTE_CHARS, claimed};
pub(crate) use folder_look::{entries as folder_entries, stamp as folder_stamp};
pub use hits::{Hit, hits, in_file};
pub use item::{Item, SYMBOL_MARK};
pub use lapse::LAPSE_AFTER;
pub use marks::Marks;
pub use overlap::{Overlap, Symbols, overlap};
pub use presence::{Mark, MarkGuard, alive, parent};
pub use recall::{ENVAI, envai_on_path};
pub use seat::{NEWS_SHOWN, Seat};
pub use seats::Seats;
pub use session::session_id;
pub use store::{BOARDS_DIR, Board, KEPT};
pub use symbols::{Outlined, Source, Worktree};
pub(crate) use turn::{TURN_WAIT, Turn};
pub(crate) use view::MICROS_PER_MINUTE;
pub use view::{
    ORIENTATION, STALE_AFTER, claim_line, claims_of, entry_line, last_seen, latest, look_since,
    newest, news, open_claims, present_line, reader_in, render, shown, since, you_are,
};

use std::time::{SystemTime, UNIX_EPOCH};

/// Now, in the board's microseconds since 1970.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_micros() as u64)
}
