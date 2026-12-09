//! The calls of `codeglance recall` made while developing it, kept out of
//! the tally: one handed a transcript to read (`--transcript`), or one run
//! inside codeglance's own source tree. They test the command, and they
//! are no agent looking a past session up.

use super::Call;
use crate::regular_file::read_regular_text;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The call's names, as `classify` gives them.
const RECALLS: &[&str] = &["cli recall", "recall"];
/// The option that hands recall a transcript to read.
const TRANSCRIPT: &str = "--transcript";
const MANIFEST: &str = "Cargo.toml";
/// The line of a manifest that names codeglance's own package.
const OWN_PACKAGE: &str = "name = \"codeglance\"";
/// The most bytes of a manifest read: past it, it is no package's.
const MANIFEST_MAX_BYTES: u64 = 64 * 1024;

/// Whether each folder is inside codeglance's source tree, found once.
#[derive(Default)]
pub(super) struct Development {
    trees: HashMap<PathBuf, bool>,
}

impl Development {
    /// Whether `call`, with `input`, made in `cwd`, is a recall made while
    /// developing it.
    pub fn is_development(&mut self, call: &Call, input: &serde_json::Value, cwd: &str) -> bool {
        let Call::Codeglance(name) = call else {
            return false;
        };
        if !RECALLS.contains(&name.as_str()) {
            return false;
        }
        let command = input["command"].as_str().unwrap_or_default();
        let handed = crate::shell::words(command)
            .iter()
            .any(|word| word == TRANSCRIPT || word.starts_with(&format!("{TRANSCRIPT}=")));
        handed || self.in_own_tree(Path::new(cwd))
    }

    /// Whether `cwd`, absolute, is inside a tree whose nearest manifest is
    /// codeglance's own.
    fn in_own_tree(&mut self, cwd: &Path) -> bool {
        if !cwd.is_absolute() {
            return false;
        }
        if let Some(known) = self.trees.get(cwd) {
            return *known;
        }
        let own = cwd
            .ancestors()
            .find_map(|dir| read_regular_text(&dir.join(MANIFEST), MANIFEST_MAX_BYTES))
            .is_some_and(|manifest| manifest.lines().any(|line| line.trim() == OWN_PACKAGE));
        self.trees.insert(cwd.to_path_buf(), own);
        own
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn recall(command: &str) -> (Call, serde_json::Value) {
        (
            Call::Codeglance("cli recall".into()),
            json!({ "command": command }),
        )
    }

    #[test]
    fn a_recall_handed_a_transcript_or_run_in_codeglance_is_development() {
        let own = tempfile::tempdir().unwrap();
        std::fs::write(
            own.path().join(MANIFEST),
            "[package]\nname = \"codeglance\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(own.path().join(".worktrees/x/src")).unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join(MANIFEST), "[package]\nname = \"shop\"\n").unwrap();
        let bare = tempfile::tempdir().unwrap();
        let mut development = Development::default();
        let mut is = |call: &Call, input: &serde_json::Value, cwd: &Path| {
            development.is_development(call, input, cwd.to_str().unwrap())
        };
        let (call, plain) = recall("codeglance recall words");
        let (_, handed) = recall("codeglance recall --transcript t.jsonl words");
        let (_, handed_eq) = recall("codeglance recall --transcript=t.jsonl words");
        assert!(is(&call, &handed, bare.path()));
        assert!(is(&call, &handed_eq, bare.path()));
        assert!(is(&call, &plain, own.path()));
        assert!(is(&call, &plain, &own.path().join(".worktrees/x/src")));
        let mcp = Call::Codeglance("recall".into());
        assert!(is(&mcp, &json!({}), own.path()));
        assert!(!is(&call, &plain, other.path()));
        assert!(!is(&call, &plain, bare.path()));
        assert!(!is(&call, &plain, Path::new("relative")));
        let search = Call::Codeglance("cli search".into());
        assert!(!is(&search, &handed, own.path()));
        assert!(!is(&Call::Grep, &handed, own.path()));
    }

    #[test]
    fn a_folder_is_looked_at_once() {
        let own = tempfile::tempdir().unwrap();
        let manifest = own.path().join(MANIFEST);
        std::fs::write(&manifest, "name = \"codeglance\"\n").unwrap();
        let mut development = Development::default();
        let (call, plain) = recall("codeglance recall x");
        let cwd = own.path().to_str().unwrap();
        assert!(development.is_development(&call, &plain, cwd));
        std::fs::remove_file(&manifest).unwrap();
        assert!(development.is_development(&call, &plain, cwd));
    }
}
