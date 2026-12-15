//! The orientation experiment (#6): which arm each subagent was drawn
//! into at its start, kept in its own folder so `stats` can compare the
//! arms. 70% get the orientation, 30% nothing; the arm is drawn from a
//! hash of the subagent's id, so a resumed subagent keeps its arm and
//! nothing random or remote is involved.

use super::{session_dir, subagent_name};
use std::path::Path;

/// The file in a subagent's folder that names its arm.
const ARM_FILE: &str = "orientation-arm";
/// Of every hundred subagents, how many get the orientation.
const ORIENTATION_PERCENT: u64 = 70;
const PERCENT: u64 = 100;
/// How many bytes of the hash draw the arm.
const DRAWN_BYTES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Arm {
    Orientation,
    None,
}

impl Arm {
    /// The arm of the subagent `agent`, the same at every start of it.
    pub fn of(agent: &str) -> Arm {
        let hash = crate::hash::sha256(agent.as_bytes());
        let drawn = u64::from_str_radix(&hash[..DRAWN_BYTES * 2], 16).unwrap_or_default();
        match drawn % PERCENT < ORIENTATION_PERCENT {
            true => Arm::Orientation,
            false => Arm::None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Arm::Orientation => "orientation",
            Arm::None => "none",
        }
    }

    fn named(name: &str) -> Option<Arm> {
        [Arm::Orientation, Arm::None]
            .into_iter()
            .find(|arm| arm.name() == name)
    }

    /// Keeps the arm in the folder of `session`'s subagent `agent`; a
    /// failed write only leaves that subagent out of the comparison.
    pub fn record(self, sessions: &Path, session: &str, agent: &str) {
        let dir = session_dir::of(sessions, &subagent_name(session, agent));
        if session_dir::create_private_dir(&dir).is_ok() {
            let _ = crate::atomic::write_private(&dir.join(ARM_FILE), self.name().as_bytes());
        }
    }

    /// The arm kept for `session`'s subagent `agent`, if one was.
    pub fn recorded(sessions: &Path, session: &str, agent: &str) -> Option<Arm> {
        let dir = session_dir::of(sessions, &subagent_name(session, agent));
        Arm::named(std::fs::read_to_string(dir.join(ARM_FILE)).ok()?.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arm_is_drawn_from_the_id_the_same_each_time_about_seven_in_ten() {
        assert_eq!(Arm::of("a01fd12668c7a2acf"), Arm::of("a01fd12668c7a2acf"));
        let drawn: Vec<Arm> = (0..10_000)
            .map(|n| Arm::of(&format!("a{n:016x}")))
            .collect();
        let oriented = drawn.iter().filter(|arm| **arm == Arm::Orientation).count();
        assert!((6_800..7_200).contains(&oriented), "{oriented}");
    }

    #[test]
    fn an_arm_recorded_is_read_back_and_nothing_else_is() {
        let sessions = tempfile::tempdir().unwrap();
        let at = sessions.path();
        for arm in [Arm::Orientation, Arm::None] {
            arm.record(at, "s1", arm.name());
            assert_eq!(Arm::recorded(at, "s1", arm.name()), Some(arm));
        }
        assert_eq!(Arm::recorded(at, "s1", "other"), None, "never drawn");
        assert_eq!(Arm::recorded(at, "s2", "orientation"), None);
        let dir = at.join("s1-agent-x");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(ARM_FILE), "maybe").unwrap();
        assert_eq!(Arm::recorded(at, "s1", "x"), None, "an unknown arm");
    }
}
