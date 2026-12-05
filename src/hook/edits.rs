//! The files a tool call changes, whichever agent made it: Claude Code's
//! edit tools name one file in a field, Codex's `apply_patch` names each
//! file of its patch in a header line, relative to the session's directory.

use crate::neighbours::edited_path;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Codex's tool that edits files, and the input field holding its patch.
const APPLY_PATCH: &str = "apply_patch";
const PATCH_FIELD: &str = "command";
/// The patch lines that name a file it changes, adds, deletes or moves to.
const FILE_HEADERS: &[&str] = &[
    "*** Update File: ",
    "*** Add File: ",
    "*** Delete File: ",
    "*** Move to: ",
];

/// The files the call of `tool` with `input` changes, absolute against
/// `cwd`, each once; none for a tool that changes no file.
pub(super) fn edited_files(tool: &str, input: &Value, cwd: &Path) -> Vec<PathBuf> {
    let named: Vec<&str> = match tool {
        APPLY_PATCH => input[PATCH_FIELD].as_str().map(patched).unwrap_or_default(),
        _ => edited_path(tool, input).into_iter().collect(),
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for file in named.into_iter().map(|name| cwd.join(name)) {
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

/// The files a patch's header lines name, in the order they come.
fn patched(patch: &str) -> Vec<&str> {
    patch
        .lines()
        .filter_map(|line| {
            FILE_HEADERS
                .iter()
                .find_map(|header| line.strip_prefix(header))
        })
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CWD: &str = "/repo/src";

    fn files(tool: &str, input: Value) -> Vec<PathBuf> {
        edited_files(tool, &input, Path::new(CWD))
    }

    #[test]
    fn a_claude_edit_names_its_one_file() {
        assert_eq!(
            files("Edit", json!({"file_path": "/repo/a.rs"})),
            [PathBuf::from("/repo/a.rs")]
        );
        assert!(files("Read", json!({"file_path": "/repo/a.rs"})).is_empty());
        assert!(files("Edit", json!({})).is_empty());
    }

    #[test]
    fn a_codex_patch_names_every_file_against_the_directory_once() {
        let patch = "*** Begin Patch\n\
                     *** Update File: lib.rs\n@@\n-a\n+b\n\
                     *** Add File: /repo/new.rs\n+x\n\
                     *** Delete File: old.rs\n\
                     *** Update File: from.rs\n*** Move to: to.rs\n\
                     *** Update File:   lib.rs  \n@@\n-c\n+d\n\
                     *** End Patch";
        assert_eq!(
            files("apply_patch", json!({ "command": patch })),
            [
                "/repo/src/lib.rs",
                "/repo/new.rs",
                "/repo/src/old.rs",
                "/repo/src/from.rs",
                "/repo/src/to.rs"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn a_patch_without_file_headers_or_without_a_patch_changes_nothing() {
        let body = "*** Begin Patch\n+*** Update File: inside.rs\n*** Update File: \n*** End Patch";
        assert!(files("apply_patch", json!({ "command": body })).is_empty());
        assert!(files("apply_patch", json!({})).is_empty());
        assert!(files("Bash", json!({ "command": "*** Update File: a.rs" })).is_empty());
    }
}
