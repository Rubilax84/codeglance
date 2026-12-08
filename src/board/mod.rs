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

mod callers;
mod entry;
mod marks;
mod presence;
mod recall;
mod seat;
mod seats;
mod session;
mod store;
mod view;

pub use callers::Callers;
pub use entry::{CLAIMED_MAX, Entry, Kind, NOTE_CHARS, claimed};
pub use marks::Marks;
pub use presence::{Mark, MarkGuard, alive, parent};
pub use recall::envai_on_path;
pub use seat::{CLAIM_MAX_MINUTES, CLAIM_MINUTES, NEWS_SHOWN, Seat};
pub use seats::Seats;
pub use session::session_id;
pub use store::{BOARDS_DIR, Board, KEPT};
pub use view::{
    ORIENTATION, claim_line, claims_of, entry_line, latest, look_since, newest, news, open_claims,
    present_line, reader_in, render, shown, you_are,
};

use std::time::{SystemTime, UNIX_EPOCH};

/// Now, in the board's microseconds since 1970.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_micros() as u64)
}
