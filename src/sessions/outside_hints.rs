//! How many hints about a repository outside the session's reach a session
//! was given (#25), kept in its folder for `stats` to count.

use super::session_dir;
use std::path::Path;

/// The file in a session's folder that holds the count, a number.
pub const FILE: &str = "outside-hinted";

/// The hints given to the session `session` of the sessions' folder
/// `sessions`; none without a count kept.
pub fn count(sessions: &Path, session: &str) -> usize {
    std::fs::read_to_string(session_dir::of(sessions, session).join(FILE))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_kept_is_read_back_and_a_missing_or_broken_one_is_none() {
        let sessions = tempfile::tempdir().unwrap();
        assert_eq!(count(sessions.path(), "s"), 0);
        let dir = session_dir::of(sessions.path(), "s");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), "3\n").unwrap();
        assert_eq!(count(sessions.path(), "s"), 3);
        std::fs::write(dir.join(FILE), "many").unwrap();
        assert_eq!(count(sessions.path(), "s"), 0);
    }
}
