//! `SubagentStart` as an experiment (#6): does an orientation at a
//! subagent's start move its lookups to codeglance and cut the code it
//! reads? Each subagent is drawn into an arm by a hash of its id
//! (`sessions::arm`): `orientation` is told how to look code up and the
//! shape of the repository, `none` is told nothing. The arm is kept in the
//! subagent's folder for `stats` to compare. A start without an id has
//! no arm and gets the orientation; one without a transcript is not
//! recorded. `CODEGLANCE_ORIENTATION=off` turns all of it off: nothing is
//! said, nothing recorded.

use super::board_memory::AGENT_ID;
use super::orientation::{LOOKUPS, Orientation};
use crate::sessions::arm::Arm;
use crate::sessions::session_name;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The setting that turns the orientation and its experiment off.
pub const SETTING_ENV: &str = "CODEGLANCE_ORIENTATION";

pub struct SubagentStart {
    orientation: Orientation,
    /// Where each session keeps its files; without one nothing is recorded.
    sessions: Option<PathBuf>,
}

impl SubagentStart {
    pub fn new(orientation: Orientation, sessions: Option<PathBuf>) -> Self {
        SubagentStart {
            orientation,
            sessions,
        }
    }

    /// What the subagent starting in `event` is told, by its arm.
    pub fn context(&self, event: &Value, now: SystemTime) -> Option<String> {
        let arm = match event[AGENT_ID].as_str() {
            Some(agent) => {
                let arm = Arm::of(agent);
                self.record(event, agent, arm);
                arm
            }
            None => Arm::Orientation,
        };
        match arm {
            Arm::None => None,
            Arm::Orientation => Some(match self.orientation.context(event, now) {
                Some(shape) => format!("{LOOKUPS}\n{shape}"),
                None => LOOKUPS.to_owned(),
            }),
        }
    }

    fn record(&self, event: &Value, agent: &str, arm: Arm) {
        let (Some(sessions), Some(transcript)) =
            (&self.sessions, event["transcript_path"].as_str())
        else {
            return;
        };
        if sessions.is_absolute() {
            arm.record(sessions, &session_name(Path::new(transcript)), agent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Ids drawn into each arm (`Arm::of` is a hash, so they are found).
    fn id_in(arm: Arm) -> String {
        (0..)
            .map(|n| format!("a{n:x}"))
            .find(|id| Arm::of(id) == arm)
            .unwrap()
    }

    struct Start {
        home: tempfile::TempDir,
    }

    impl Start {
        fn new() -> Self {
            Start {
                home: tempfile::tempdir().unwrap(),
            }
        }

        fn sessions(&self) -> PathBuf {
            self.home.path().join("sessions")
        }

        fn hook(&self, sessions: Option<PathBuf>) -> SubagentStart {
            SubagentStart::new(
                Orientation::new(self.home.path().join("orientation")),
                sessions,
            )
        }

        fn context(&self, event: &Value) -> Option<String> {
            self.hook(Some(self.sessions()))
                .context(event, SystemTime::now())
        }
    }

    fn event(agent: Option<&str>) -> Value {
        let mut event = json!({"hook_event_name": "SubagentStart", "cwd": "/",
                               "transcript_path": "/p/s1.jsonl"});
        if let Some(agent) = agent {
            event["agent_id"] = json!(agent);
        }
        event
    }

    #[test]
    fn the_orientation_arm_is_told_how_to_look_up_and_recorded() {
        let start = Start::new();
        let agent = id_in(Arm::Orientation);
        assert_eq!(
            start.context(&event(Some(&agent))).as_deref(),
            Some(LOOKUPS),
            "outside a repository: no shape, the lookups still"
        );
        assert_eq!(
            Arm::recorded(&start.sessions(), "s1", &agent),
            Some(Arm::Orientation)
        );
    }

    #[test]
    fn the_none_arm_is_told_nothing_and_recorded() {
        let start = Start::new();
        let agent = id_in(Arm::None);
        assert_eq!(start.context(&event(Some(&agent))), None);
        assert_eq!(
            Arm::recorded(&start.sessions(), "s1", &agent),
            Some(Arm::None)
        );
    }

    #[test]
    fn without_an_id_the_orientation_is_given_and_nothing_recorded() {
        let start = Start::new();
        assert_eq!(start.context(&event(None)).as_deref(), Some(LOOKUPS));
        assert!(!start.sessions().exists());
    }

    #[test]
    fn without_a_transcript_or_an_absolute_sessions_folder_nothing_is_recorded() {
        let start = Start::new();
        let agent = id_in(Arm::None);
        let mut no_transcript = event(Some(&agent));
        no_transcript["transcript_path"] = Value::Null;
        assert_eq!(start.context(&no_transcript), None, "the arm still holds");
        assert!(!start.sessions().exists());
        let relative = start.hook(Some(PathBuf::from("sessions")));
        assert_eq!(
            relative.context(&event(Some(&agent)), SystemTime::now()),
            None
        );
        assert!(!Path::new("sessions").exists());
        let nowhere = start.hook(None);
        assert_eq!(
            nowhere.context(&event(Some(&agent)), SystemTime::now()),
            None
        );
        assert!(!start.sessions().exists());
    }
}
