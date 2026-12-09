//! A path typed on the command line is relative to where the person stands,
//! not to the repository's root: `codeglance file a.ts` in `sub/` means
//! `sub/a.ts`. It is turned into the root-relative path the tools take, so
//! it still goes through their guard (`..` out of the root is refused
//! there). Outside the root (`--repo` from elsewhere) paths stay as given.
//! The MCP tools are not touched: a model's paths stay root-relative.

use codeglance::board::SYMBOL_MARK;
use std::path::{Path, PathBuf};

/// Where the commands stand inside the root, as the root-relative prefix
/// of what they are given.
pub struct Here {
    /// `sub/dir` of the current directory; empty at the root or outside it.
    prefix: String,
    dir: PathBuf,
}

impl Here {
    /// The current directory `dir` against the root `root`.
    pub fn new(dir: &Path, root: &Path) -> Here {
        let prefix = match (dir.canonicalize(), root.canonicalize()) {
            (Ok(dir), Ok(root)) => dir
                .strip_prefix(&root)
                .ok()
                .and_then(Path::to_str)
                .map(str::to_owned)
                .unwrap_or_default(),
            _ => String::new(),
        };
        Here {
            prefix,
            dir: dir.to_path_buf(),
        }
    }

    /// A file or directory `input`, relative to the current directory
    /// unless absolute.
    pub fn path(&self, input: &str) -> String {
        match self.prefix.is_empty() || input.is_empty() || Path::new(input).is_absolute() {
            true => input.to_owned(),
            false => format!("{}/{input}", self.prefix),
        }
    }

    /// `input` as `path` when it names something here; otherwise as given,
    /// a project's name, an import alias or a task's name.
    pub fn target(&self, input: &str) -> String {
        match self.dir.join(input).symlink_metadata().is_ok() {
            true => self.path(input),
            false => input.to_owned(),
        }
    }

    /// Each claim of `claims` with its file as `target`: `only.ts#Cart.add`
    /// in `sub/` is `sub/only.ts#Cart.add`.
    pub fn claims(&self, claims: &[String]) -> Vec<String> {
        claims
            .iter()
            .map(|claim| match claim.split_once(SYMBOL_MARK) {
                Some((file, symbol)) => format!("{}{SYMBOL_MARK}{symbol}", self.target(file)),
                None => self.target(claim),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Here;
    use std::fs;

    #[test]
    fn a_path_is_taken_from_where_the_command_stands_inside_the_root() {
        let root = tempfile::tempdir().unwrap();
        let sub = root.path().join("sub");
        fs::create_dir_all(sub.join("dir")).unwrap();
        fs::write(sub.join("a.ts"), "").unwrap();
        let here = Here::new(&sub, root.path());
        assert_eq!(here.path("a.ts"), "sub/a.ts");
        assert_eq!(here.path("../b.ts"), "sub/../b.ts", "the guard resolves it");
        assert_eq!(here.path("/abs/a.ts"), "/abs/a.ts");
        assert_eq!(here.path(""), "");
        assert_eq!(here.target("dir"), "sub/dir", "a directory here");
        assert_eq!(here.target("a.ts"), "sub/a.ts");
        assert_eq!(here.target("web-client"), "web-client", "a name");
        let claims = ["a.ts#Cart.add", "dir", "a task", "gone.ts#x"].map(String::from);
        assert_eq!(
            here.claims(&claims),
            ["sub/a.ts#Cart.add", "sub/dir", "a task", "gone.ts#x"]
        );
    }

    #[test]
    fn at_the_root_or_outside_it_a_path_is_as_given() {
        let root = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(root.path().join("a.ts"), "").unwrap();
        fs::write(elsewhere.path().join("a.ts"), "").unwrap();
        for dir in [root.path(), elsewhere.path()] {
            let here = Here::new(dir, root.path());
            assert_eq!(here.path("a.ts"), "a.ts");
            assert_eq!(here.target("a.ts"), "a.ts");
        }
        let gone = root.path().join("gone");
        assert_eq!(Here::new(&gone, root.path()).path("a.ts"), "a.ts");
    }
}
