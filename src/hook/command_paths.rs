//! The paths a hook prints inside a command for the agent to run
//! (`codeglance file <path>`, `--in <path>`, `git diff -- <path>`). The
//! agent runs it where its shell stands, the event's `cwd`, and there the
//! command line takes a path from the current directory, as git does: a
//! path from the repository's top level would be read below `cwd` a second
//! time. Every guard writes such a path through here, never on its own.

use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Where the commands a hook suggests are run from.
pub struct CommandPaths {
    /// The event's `cwd`, its real path; `None` without one.
    cwd: Option<PathBuf>,
}

impl CommandPaths {
    /// From the `cwd` of `event`.
    pub fn of(event: &Value) -> CommandPaths {
        match event["cwd"].as_str() {
            Some(cwd) => CommandPaths::at(Path::new(cwd)),
            None => CommandPaths { cwd: None },
        }
    }

    /// From the directory `cwd`.
    pub fn at(cwd: &Path) -> CommandPaths {
        CommandPaths {
            cwd: std::fs::canonicalize(cwd).ok(),
        }
    }

    /// `relative`, a path from the top level `root`, as a command run from
    /// the cwd names it: `src/a.ts` below it, `../lib/a.ts` beside it. As
    /// given when the cwd is not inside `root`, where the command line takes
    /// no path from it, or there is no cwd.
    pub fn named(&self, root: &Path, relative: &str) -> String {
        let below = std::fs::canonicalize(root).ok().and_then(|root| {
            let cwd = self.cwd.as_deref()?;
            cwd.strip_prefix(root).ok().map(Path::to_path_buf)
        });
        match below {
            Some(below) => from_below(&below, relative),
            None => relative.to_owned(),
        }
    }
}

/// `relative`, a path from the top level, named from the folder `below`
/// it: up past the folders the two do not share, then down.
fn from_below(below: &Path, relative: &str) -> String {
    let below: Vec<&OsStr> = below.iter().collect();
    let target: Vec<&str> = relative
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let shared = below
        .iter()
        .zip(&target)
        .take_while(|(folder, part)| **folder == OsStr::new(part))
        .count();
    let up = std::iter::repeat_n("..", below.len() - shared);
    let parts: Vec<&str> = up.chain(target[shared..].iter().copied()).collect();
    match parts.is_empty() {
        true => ".".to_owned(),
        false => parts.join("/"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn a_path_is_named_from_a_cwd_inside_the_root_below_beside_or_at_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let web = root.join("apps/web");
        fs::create_dir_all(&web).unwrap();
        let paths = CommandPaths::at(&web);
        assert_eq!(paths.named(&root, "apps/web/src/long.ts"), "src/long.ts");
        assert_eq!(paths.named(&root, "libs/a.ts"), "../../libs/a.ts");
        assert_eq!(paths.named(&root, "apps/web"), ".");
        let at_root = CommandPaths::of(&json!({ "cwd": root }));
        assert_eq!(at_root.named(&root, "apps/web/a.ts"), "apps/web/a.ts");
        let made_at = CommandPaths::at(&dir.path().join("apps/web"));
        assert_eq!(
            made_at.named(dir.path(), "apps/web/a.ts"),
            "a.ts",
            "a root and a cwd named through a link are taken at their real paths"
        );
    }

    #[test]
    fn a_cwd_outside_the_root_or_none_leaves_the_path_as_given() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let outside = CommandPaths::at(elsewhere.path());
        assert_eq!(outside.named(dir.path(), "src/a.ts"), "src/a.ts");
        let none = CommandPaths::of(&json!({}));
        assert_eq!(none.named(dir.path(), "src/a.ts"), "src/a.ts");
        let gone = CommandPaths::at(Path::new("/no/such/dir/at/all"));
        assert_eq!(gone.named(dir.path(), "src/a.ts"), "src/a.ts");
        let here = CommandPaths::at(dir.path());
        assert_eq!(here.named(Path::new("/no/such/root"), "a.ts"), "a.ts");
    }

    #[test]
    fn a_path_from_the_root_is_walked_up_and_down_from_below() {
        let below = Path::new("apps/web");
        assert_eq!(from_below(below, "apps/web/src/a.ts"), "src/a.ts");
        assert_eq!(from_below(below, "apps/api/a.ts"), "../api/a.ts");
        assert_eq!(from_below(below, "a.ts"), "../../a.ts");
        assert_eq!(from_below(below, "apps/web"), ".");
        assert_eq!(from_below(Path::new(""), "a.ts"), "a.ts");
    }
}
