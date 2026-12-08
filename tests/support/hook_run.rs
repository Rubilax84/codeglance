//! Running the hook binary on one event, the way an agent's harness does.

use serde_json::Value;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// What the hook prints for `event` with `home` as the home directory: no
/// model there, and the vectors stay in it.
pub fn hook_at_home(event: &Value, home: &Path) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .env("HOME", home)
        .env_remove("CODEGLANCE_MODEL")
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
