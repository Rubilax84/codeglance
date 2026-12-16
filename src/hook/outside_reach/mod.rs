//! `PreToolUse`: a call that reads a long source file whole, or greps for a
//! definition, in a git repository outside the session's reach (#25) runs
//! as asked with one line added to the context that names the codeglance
//! command for it. The reach guard stays as it is: nothing is refused,
//! outlined or answered from that repository, and the line only names a
//! command the agent may run with `--repo`, which asks its own questions.
//!
//! A file outside any git repository, a short one, a range over a part of
//! one and a call among other commands get nothing. A line is given at
//! once for a repository and then once in `EVERY` calls about it (see
//! `throttle`), per context, and each is counted in the session's folder
//! for `stats`. A call with no session's folder to count in gets none.

mod found;
mod pattern;
mod search;
mod throttle;

use super::board_memory::Memory;
use crate::outline::Outliners;
use crate::roots::Reach;
use crate::sessions::outside_hints::FILE as COUNT_FILE;
use found::Found;
use serde_json::Value;
use std::path::{Path, PathBuf};
use throttle::Throttle;

pub use throttle::EVERY;

pub struct OutsideReach {
    /// The folder sessions keep their own files in; without an absolute
    /// one there is nothing to count in, so no hint.
    sessions: PathBuf,
    outliners: Outliners,
}

impl OutsideReach {
    pub fn new(sessions: PathBuf, outliners: Outliners) -> Self {
        OutsideReach {
            sessions,
            outliners,
        }
    }

    /// The hint for the call of `event`, when it earns one.
    pub fn notice(&self, event: &Value) -> Option<String> {
        if !self.sessions.is_absolute() {
            return None;
        }
        let reach = Reach::of_cwd(Path::new(event["cwd"].as_str()?))?;
        let found = Found::of(event, &self.outliners, &reach)?;
        let memory = Memory::of(&self.sessions, event)?;
        if !Throttle::new(&memory).allows(found.root()) {
            return None;
        }

        self.count(event);
        Some(found.hint())
    }

    /// One more hint given to the session, its subagents' counted in it.
    fn count(&self, event: &Value) {
        if let Some(session) = Memory::of_session(&self.sessions, event) {
            let given: usize = session
                .read(COUNT_FILE)
                .and_then(|text| text.trim().parse().ok())
                .unwrap_or_default();
            session.write(COUNT_FILE, &(given + 1).to_string());
        }
    }
}

#[cfg(test)]
mod tests;
