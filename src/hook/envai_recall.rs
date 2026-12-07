//! Whether `envai recall --event` is registered in this Claude Code
//! configuration, so `codeglance hook` can step aside for the after-compaction
//! pieces and avoid duplicating them.

use crate::recall::project;
use serde_json::Value;
use std::path::{Path, PathBuf};

const ENVAI_MARKER: &str = "envai recall --event";
const PROJECTS_DIR: &str = "projects";
const SETTINGS_FILE: &str = "settings.json";

/// Whether `envai recall --event` appears in any hook command of this
/// Claude Code configuration's `settings.json`. Missing, unreadable or
/// malformed settings count as not registered.
pub(super) fn is_registered(event: &Value) -> bool {
    is_registered_with(event, project::config_dir)
}

fn is_registered_with(event: &Value, fallback: impl FnOnce() -> Option<PathBuf>) -> bool {
    let Some(dir) = config_dir(event, fallback) else {
        return false;
    };
    has_envai_hook(&dir.join(SETTINGS_FILE))
}

fn config_dir(event: &Value, fallback: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    event["transcript_path"]
        .as_str()
        .and_then(config_from_transcript)
        .or_else(fallback)
}

/// `<config>/projects/<project>/<session>.jsonl` -> `<config>`.
fn config_from_transcript(transcript: &str) -> Option<PathBuf> {
    Path::new(transcript).ancestors().find_map(|dir| {
        (dir.file_name().and_then(|name| name.to_str()) == Some(PROJECTS_DIR))
            .then(|| dir.parent())
            .flatten()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
    })
}

fn has_envai_hook(settings_path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(settings_path) else {
        return false;
    };
    let Ok(root) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    let Some(hooks) = root.get("hooks").and_then(Value::as_object) else {
        return false;
    };
    hooks.values().any(event_has_envai_hook)
}

fn event_has_envai_hook(entries: &Value) -> bool {
    let Some(entries) = entries.as_array() else {
        return false;
    };
    entries.iter().any(entry_has_envai_hook)
}

fn entry_has_envai_hook(entry: &Value) -> bool {
    if command_is_envai(entry) {
        return true;
    }
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hooks| hooks.iter().any(command_is_envai))
}

fn command_is_envai(hook: &Value) -> bool {
    hook.get("command")
        .and_then(Value::as_str)
        .is_some_and(|cmd| cmd.contains(ENVAI_MARKER))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write_settings(dir: &Path, content: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(SETTINGS_FILE), content).unwrap();
    }

    #[test]
    fn config_from_transcript_finds_config_dir_above_projects() {
        assert_eq!(
            config_from_transcript("/Users/me/.claude-work/projects/-repo/5e551on.jsonl"),
            Some(PathBuf::from("/Users/me/.claude-work"))
        );
        assert_eq!(
            config_from_transcript(
                "/Users/me/projects/app/.claude/projects/-repo/subagents/a.jsonl"
            ),
            Some(PathBuf::from("/Users/me/projects/app/.claude"))
        );
        assert_eq!(config_from_transcript("/tmp/stray.jsonl"), None);
        assert_eq!(config_from_transcript("projects/a.jsonl"), None);
        assert_eq!(config_from_transcript(""), None);
    }

    #[test]
    fn detects_envai_hook_under_any_event_and_ignores_other_keys() {
        let dir = tempfile::tempdir().unwrap();
        let nested = json!({
            "hooks": {
                "PostCompact": [
                    {
                        "hooks": [
                            {"type": "command", "command": "codeglance hook"},
                            {"type": "command", "command": "/opt/homebrew/bin/envai recall --event PostCompact"}
                        ]
                    }
                ]
            }
        });
        write_settings(dir.path(), &nested.to_string());
        assert!(has_envai_hook(&dir.path().join(SETTINGS_FILE)));

        let direct = json!({
            "hooks": {
                "SessionStart": [
                    {"type": "command", "command": "envai recall --event SessionStart"}
                ]
            }
        });
        write_settings(dir.path(), &direct.to_string());
        assert!(has_envai_hook(&dir.path().join(SETTINGS_FILE)));

        let outside_hooks = json!({
            "statusLine": {"command": "envai recall --event SessionStart"},
            "hooks": {
                "SessionStart": [
                    {"hooks": [{"type": "command", "command": "codeglance hook"}]}
                ]
            }
        });
        write_settings(dir.path(), &outside_hooks.to_string());
        assert!(!has_envai_hook(&dir.path().join(SETTINGS_FILE)));
    }

    #[test]
    fn missing_unreadable_malformed_or_unexpected_shapes_count_as_not_registered() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!has_envai_hook(&dir.path().join(SETTINGS_FILE)));

        write_settings(dir.path(), "{not valid json");
        assert!(!has_envai_hook(&dir.path().join(SETTINGS_FILE)));

        write_settings(dir.path(), r#"{"hooks": "not-an-object"}"#);
        assert!(!has_envai_hook(&dir.path().join(SETTINGS_FILE)));

        write_settings(dir.path(), r#"{"hooks": {"SessionStart": "not-an-array"}}"#);
        assert!(!has_envai_hook(&dir.path().join(SETTINGS_FILE)));

        write_settings(dir.path(), r#"{}"#);
        assert!(!has_envai_hook(&dir.path().join(SETTINGS_FILE)));

        let as_dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(as_dir.path().join(SETTINGS_FILE)).unwrap();
        assert!(!has_envai_hook(&as_dir.path().join(SETTINGS_FILE)));
    }

    #[test]
    fn prefers_transcript_config_over_fallback_and_uses_fallback_without_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let from_transcript = dir.path().join("cfg-transcript");
        let from_fallback = dir.path().join("cfg-fallback");
        let with_envai = json!({
            "hooks": {
                "SessionStart": [{"hooks": [{"type": "command", "command": "envai recall --event SessionStart"}]}]
            }
        })
        .to_string();
        write_settings(&from_fallback, &with_envai);

        let transcript = from_transcript.join("projects/-repo/5e551on.jsonl");
        let event_with_transcript = json!({"transcript_path": transcript});
        assert!(
            !is_registered_with(&event_with_transcript, || Some(from_fallback.clone())),
            "transcript's config has no settings.json, so fallback is not used"
        );

        let event_without_transcript = json!({"source": "compact"});
        assert!(
            is_registered_with(&event_without_transcript, || Some(from_fallback.clone())),
            "without transcript_path, fallback config is checked"
        );
        assert!(!is_registered_with(&event_without_transcript, || None));
    }
}
