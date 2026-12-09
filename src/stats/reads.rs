//! What a looking turn reads, and whether a read is of the file an episode
//! edits or of its test.

use super::{Call, other};
use crate::shell;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

const GLOB_TOOL: &str = "Glob";
const BASH_TOOL: &str = "Bash";

pub(super) fn has_user_text(content: &Value) -> bool {
    match content {
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(blocks) => blocks.iter().any(|block| {
            block["type"] == "text" && !block["text"].as_str().unwrap_or_default().trim().is_empty()
        }),
        _ => false,
    }
}

pub(super) fn is_lookup(name: &str, call: &Call) -> bool {
    match call {
        Call::Codeglance(_)
        | Call::Grep
        | Call::GrepInBash
        | Call::Lsp
        | Call::ReadWhole
        | Call::ReadRange => true,
        Call::Other(key) if name == GLOB_TOOL => key == GLOB_TOOL,
        Call::Other(key) if name == BASH_TOOL => matches!(
            key.as_str(),
            other::CAT | other::SED | other::HEAD_TAIL | other::LS_FIND
        ),
        Call::Other(_) => false,
    }
}

pub(super) fn read_paths(name: &str, input: &Value, call: &Call) -> Vec<String> {
    match call {
        Call::ReadWhole | Call::ReadRange if name == BASH_TOOL => {
            shell_read_paths(input["command"].as_str().unwrap_or_default())
        }
        Call::ReadWhole | Call::ReadRange => input["file_path"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(|path| vec![path.to_owned()])
            .unwrap_or_default(),
        Call::Other(key)
            if name == BASH_TOOL
                && matches!(key.as_str(), other::CAT | other::SED | other::HEAD_TAIL) =>
        {
            shell_read_paths(input["command"].as_str().unwrap_or_default())
        }
        _ => Vec::new(),
    }
}

fn shell_read_paths(command: &str) -> Vec<String> {
    let segments = shell::segments(command);
    let mut paths = Vec::new();
    for (at, dir) in shell::located(&segments, None) {
        let segment = &segments[at];
        if segment.piped {
            continue;
        }
        let all = shell::words(&segment.text);
        let words = shell::command(&all);
        let Some((first, args)) = words.split_first() else {
            continue;
        };
        let args_paths = match shell::program(first) {
            "cat" => positional_args(args, &[], false),
            "head" | "tail" => positional_args(args, &["-n", "-c", "--lines", "--bytes"], false),
            "sed" => positional_args(args, &["-e", "-f"], true),
            _ => Vec::new(),
        };
        for path in args_paths {
            let joined = if dir.as_os_str().is_empty() {
                path.to_owned()
            } else {
                dir.join(path).to_string_lossy().into_owned()
            };
            paths.push(joined);
        }
    }
    paths
}

fn positional_args<'a>(
    args: &'a [String],
    value_flags: &[&str],
    skip_script_without_value_flag: bool,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut iter = args.iter();
    let mut saw_value_flag = false;
    let mut after_double_dash = false;
    while let Some(word) = iter.next() {
        if !after_double_dash {
            if word == "--" {
                after_double_dash = true;
                continue;
            }
            if value_flags.contains(&word.as_str()) {
                saw_value_flag = true;
                let _ = iter.next();
                continue;
            }
            if word.starts_with('-') {
                continue;
            }
        }
        out.push(word.as_str());
    }
    if skip_script_without_value_flag && !saw_value_flag && !out.is_empty() {
        out.remove(0);
    }
    out
}

fn strip_dot(path: &Path) -> PathBuf {
    path.components()
        .filter(|component| !matches!(component, Component::CurDir))
        .collect()
}

fn same_file(read: &Path, edited: &Path) -> bool {
    let read = strip_dot(read);
    let edited = strip_dot(edited);
    if read.as_os_str().is_empty() || edited.as_os_str().is_empty() {
        return false;
    }
    read == edited || read.ends_with(&edited) || edited.ends_with(&read)
}

fn is_test_of(read: &Path, edited: &Path) -> bool {
    let Some(stem) = edited
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
    else {
        return false;
    };
    let Some(read_name) = read.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let same_stem_test = read_name.strip_prefix(stem).is_some_and(|rest| {
        rest.starts_with(".spec.") || rest.starts_with(".test.") || rest.starts_with("_test.")
    });
    if same_stem_test {
        return true;
    }
    let under_tests = read
        .parent()
        .is_some_and(|parent| parent.components().any(|c| c.as_os_str() == "tests"));
    under_tests && read_name.contains(stem)
}

pub(super) fn matches_edited_or_test(read_path: &str, edited_path: &str) -> bool {
    let read = Path::new(read_path);
    let edited = Path::new(edited_path);
    same_file(read, edited) || is_test_of(read, edited)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edited_file_and_its_tests_match_while_unrelated_files_do_not() {
        let edited = "/repo/src/orders.ts";
        assert!(matches_edited_or_test("/repo/src/orders.ts", edited));
        assert!(matches_edited_or_test("src/orders.ts", edited));
        assert!(matches_edited_or_test("./src/orders.ts", edited));
        assert!(matches_edited_or_test("/repo/src/orders.spec.ts", edited));
        assert!(matches_edited_or_test("/repo/src/orders.test.ts", edited));
        assert!(matches_edited_or_test("/repo/src/orders_test.go", edited));
        assert!(matches_edited_or_test("/repo/tests/orders.rs", edited));
        assert!(matches_edited_or_test("/repo/tests/e2e_orders.rs", edited));

        assert!(!matches_edited_or_test("/repo/src/other.ts", edited));
        assert!(!matches_edited_or_test(
            "/repo/src/orders_helper.ts",
            edited
        ));
        assert!(!matches_edited_or_test("/repo/tests/other.rs", edited));
        assert!(!matches_edited_or_test("", edited));
    }

    #[test]
    fn shell_read_paths_extracts_cat_sed_and_head_targets() {
        assert_eq!(shell_read_paths("cat src/a.rs"), vec!["src/a.rs"]);
        assert_eq!(
            shell_read_paths("cd src && cat -n a.rs b.rs"),
            vec!["src/a.rs", "src/b.rs"]
        );
        assert_eq!(
            shell_read_paths("sed -n '1,40p' src/a.rs"),
            vec!["src/a.rs"]
        );
        assert_eq!(
            shell_read_paths("sed -n -e '1,40p' src/a.rs"),
            vec!["src/a.rs"]
        );
        assert_eq!(shell_read_paths("head -n 20 src/a.rs"), vec!["src/a.rs"]);
        assert_eq!(shell_read_paths("head -20 src/a.rs"), vec!["src/a.rs"]);
        assert_eq!(shell_read_paths("tail -n 10 src/a.rs"), vec!["src/a.rs"]);
        assert!(shell_read_paths("ls -la src").is_empty());
    }
}
