//! Where in each file a tool call's change now stands, once it is made:
//! an edit's new text wherever it is in the file (every place, when it is
//! in several), and the whole file for what cannot be placed - a file
//! written whole, a patch, a notebook, an edit that only removed text, or
//! one whose new text is not there any more.

use super::edits::edited_files;
use crate::diff::Lines;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The tools whose input holds the new text of one edit, and of several.
const EDIT_TOOL: &str = "Edit";
const MULTI_EDIT_TOOL: &str = "MultiEdit";
const NEW_TEXT: &str = "new_string";
const EDITS: &str = "edits";

/// Each file the call of `tool` with `input` changed, with the lines its
/// change stands at, reading the file only when `placed` asks for it.
pub(super) struct EditedFile {
    pub file: PathBuf,
    texts: Vec<String>,
}

impl EditedFile {
    /// The lines the change stands at now; the whole file when it cannot
    /// be placed. Reads the file.
    pub fn lines(&self) -> Vec<Lines> {
        placed(&self.file, &self.texts).unwrap_or_else(|| vec![Lines::WHOLE])
    }
}

pub(super) fn edited(tool: &str, input: &Value, cwd: &Path) -> Vec<EditedFile> {
    let texts: Vec<String> = match tool {
        EDIT_TOOL => input[NEW_TEXT]
            .as_str()
            .map(str::to_owned)
            .into_iter()
            .collect(),
        MULTI_EDIT_TOOL => input[EDITS]
            .as_array()
            .map(|edits| {
                edits
                    .iter()
                    .filter_map(|edit| edit[NEW_TEXT].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    edited_files(tool, input, cwd)
        .into_iter()
        .map(|file| EditedFile {
            file,
            texts: texts.clone(),
        })
        .collect()
}

/// The lines each of `texts` stands at in `file`; `None` when there is no
/// text to look for, one is empty or not found, or the file cannot be read.
fn placed(file: &Path, texts: &[String]) -> Option<Vec<Lines>> {
    if texts.is_empty() || texts.iter().any(|text| text.trim().is_empty()) {
        return None;
    }
    let content = std::fs::read_to_string(file).ok()?;
    let mut lines = Vec::new();
    for text in texts {
        let before = lines.len();
        for (at, _) in content.match_indices(text.as_str()) {
            let start = content[..at].matches('\n').count() + 1;
            let end = start + text.trim_end_matches('\n').matches('\n').count();
            lines.push(Lines { start, end });
        }
        if lines.len() == before {
            return None;
        }
    }
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FILE: &str =
        "class Cart {\n  add() {\n    one();\n  }\n  total() {\n    two();\n    two();\n  }\n}\n";

    fn lines_of(tool: &str, input: Value) -> Vec<Vec<Lines>> {
        edited(tool, &input, Path::new("/"))
            .iter()
            .map(EditedFile::lines)
            .collect()
    }

    #[test]
    fn an_edit_stands_where_its_new_text_is_now_every_place_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cart.ts");
        std::fs::write(&file, FILE).unwrap();
        let edit = |new: &str| lines_of("Edit", json!({"file_path": file, "new_string": new}));
        assert_eq!(edit("    one();\n"), [vec![Lines { start: 3, end: 3 }]]);
        assert_eq!(
            edit("total() {\n    two();"),
            [vec![Lines { start: 5, end: 6 }]]
        );
        assert_eq!(
            edit("two();"),
            [vec![Lines { start: 6, end: 6 }, Lines { start: 7, end: 7 }]]
        );
        let multi = lines_of(
            "MultiEdit",
            json!({"file_path": file, "edits": [{"new_string": "one();"}, {"new_string": "add()"}]}),
        );
        assert_eq!(
            multi,
            [vec![Lines { start: 3, end: 3 }, Lines { start: 2, end: 2 }]]
        );
    }

    #[test]
    fn what_cannot_be_placed_is_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cart.ts");
        std::fs::write(&file, FILE).unwrap();
        let whole = vec![vec![Lines::WHOLE]];
        let edit = |new: Value| lines_of("Edit", json!({"file_path": file, "new_string": new}));
        assert_eq!(edit(json!("")), whole, "it only removed text");
        assert_eq!(edit(json!("gone()")), whole, "not there any more");
        assert_eq!(edit(json!(null)), whole);
        assert_eq!(
            lines_of(
                "Edit",
                json!({"file_path": dir.path().join("none.ts"), "new_string": "x"})
            ),
            whole,
            "no file"
        );
        assert_eq!(
            lines_of("Write", json!({"file_path": file, "content": FILE})),
            whole
        );
        assert_eq!(
            lines_of(
                "MultiEdit",
                json!({"file_path": file, "edits": [{"new_string": "one();"}, {"new_string": "gone"}]})
            ),
            whole,
            "one edit not found"
        );
        assert!(lines_of("Read", json!({"file_path": file})).is_empty());
    }
}
