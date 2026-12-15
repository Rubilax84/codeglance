//! The Claude Code profile envai starts in a folder, asked of envai itself
//! (`envai status --json`, whose `profile` is the configuration folder):
//! argv only, no shell, a short wait, and an answer used only when it is an
//! existing absolute folder. envai missing, failing, slow or answering
//! anything else is no answer.

use crate::board::ENVAI;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// envai answers in well under a tenth of a second; past this it is stuck,
/// and `stats` goes on without it.
const LIMIT: Duration = Duration::from_secs(1);
/// The field of `envai status --json` naming the profile's folder.
const PROFILE_FIELD: &str = "profile";

/// The configuration folder of the profile envai runs in `dir`; `None`
/// when envai is not installed, fails (no profile is used there), takes
/// longer than `LIMIT`, or names no existing absolute folder.
pub fn profile(dir: &Path) -> Option<PathBuf> {
    let mut envai = Command::new(ENVAI);
    envai.args(["status", "--json"]).current_dir(dir);
    profile_in(&crate::process::output(envai, LIMIT)?)
}

/// The `profile` of `envai status --json`'s answer `json`, when it is an
/// absolute path to a folder that exists.
fn profile_in(json: &str) -> Option<PathBuf> {
    let status: Value = serde_json::from_str(json).ok()?;
    let dir = PathBuf::from(status[PROFILE_FIELD].as_str()?);
    (dir.is_absolute() && dir.is_dir()).then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_profile_is_the_existing_absolute_folder_envai_names() {
        let dir = tempfile::tempdir().unwrap();
        let answer = json!({"profile": dir.path(), "root": "/x"}).to_string();
        assert_eq!(profile_in(&answer), Some(dir.path().to_path_buf()));
    }

    #[test]
    fn anything_else_envai_says_is_no_profile() {
        assert!(
            Path::new("src").is_dir(),
            "a relative folder that exists here"
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, "{}").unwrap();
        for answer in [
            String::new(),
            "✗ no profile is used in this folder".to_owned(),
            json!({}).to_string(),
            json!({"profile": 7}).to_string(),
            json!({"profile": "src"}).to_string(),
            json!({"profile": "/no/such/folder"}).to_string(),
            json!({"profile": file}).to_string(),
        ] {
            assert_eq!(profile_in(&answer), None, "{answer}");
        }
    }
}
