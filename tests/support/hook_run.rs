//! Running the hook binary on one event, the way an agent's harness does.

use serde_json::Value;
use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// What the hook prints for `event` with `home` as the home directory: no
/// model there, and the vectors stay in it.
pub fn hook_at_home(event: &Value, home: &Path) -> String {
    hook_with_env(event, home, &[])
}

/// `hook_at_home` with `envs` set for the hook.
pub fn hook_with_env(event: &Value, home: &Path, envs: &[(&str, &OsStr)]) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .env("HOME", home)
        .env_remove("CODEGLANCE_MODEL")
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

/// A TypeScript file of `lines` constants.
pub fn source(lines: usize) -> String {
    (0..lines)
        .map(|n| format!("export const c{n} = {n};\n"))
        .collect()
}

/// The reason, when the hook refused.
pub fn refused(out: &str) -> Option<String> {
    if out.is_empty() {
        return None;
    }
    let answer: Value = serde_json::from_str(out).unwrap();
    let decision = &answer["hookSpecificOutput"];
    assert_eq!(decision["hookEventName"], "PreToolUse");
    assert_eq!(decision["permissionDecision"], "deny");
    Some(
        decision["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}
