//! The branch a checkout is on, read from its `HEAD` file rather than by
//! starting git: a hook asks it, and a git process costs more than the
//! rest of the hook. A worktree's `.git` is a file naming its own folder,
//! whose `HEAD` is read instead.

use crate::regular_file::read_regular;
use std::path::{Path, PathBuf};

const GIT_DIR: &str = ".git";
const HEAD_FILE: &str = "HEAD";
const GITDIR_LINE: &str = "gitdir:";
const BRANCH_REF: &str = "ref: refs/heads/";
/// The most of a `.git` file or a `HEAD` read: either is one short line.
const MOST_BYTES: u64 = 4096;

/// The branch the checkout at `root` is on; `None` when its `HEAD` is
/// detached or cannot be read.
pub fn branch(root: &Path) -> Option<String> {
    let head = text_of(&git_dir(root)?.join(HEAD_FILE))?;
    let name = head.trim_end().strip_prefix(BRANCH_REF)?;
    (!name.is_empty()).then(|| name.to_owned())
}

/// The checkout's git folder: `.git` itself, or the folder a `.git` file
/// names (from `root` when it is relative).
fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(GIT_DIR);
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let named = text_of(&dot_git)?;
    let dir = named.trim_end().strip_prefix(GITDIR_LINE)?.trim();
    (!dir.is_empty()).then(|| root.join(dir))
}

fn text_of(file: &Path) -> Option<String> {
    String::from_utf8(read_regular(file, MOST_BYTES)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_checkout_on_a_branch_names_it_and_a_detached_one_none() {
        let dir = tempfile::tempdir().unwrap();
        let git = dir.path().join(".git");
        fs::create_dir(&git).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/feat/7-claim\n").unwrap();
        assert_eq!(branch(dir.path()).as_deref(), Some("feat/7-claim"));
        fs::write(
            git.join("HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(branch(dir.path()), None, "detached");
        fs::write(git.join("HEAD"), "ref: refs/heads/\n").unwrap();
        assert_eq!(branch(dir.path()), None, "no name");
        assert_eq!(branch(&dir.path().join("nowhere")), None);
    }

    #[test]
    fn a_worktree_reads_the_head_of_the_folder_its_git_file_names() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main/.git/worktrees/x");
        fs::create_dir_all(&main).unwrap();
        fs::write(main.join("HEAD"), "ref: refs/heads/side\n").unwrap();
        let tree = dir.path().join("tree");
        fs::create_dir(&tree).unwrap();
        fs::write(tree.join(".git"), format!("gitdir: {}\n", main.display())).unwrap();
        assert_eq!(branch(&tree).as_deref(), Some("side"));
        fs::write(tree.join(".git"), "gitdir: ../main/.git/worktrees/x\n").unwrap();
        assert_eq!(branch(&tree).as_deref(), Some("side"), "relative");
        fs::write(tree.join(".git"), "not a git file\n").unwrap();
        assert_eq!(branch(&tree), None);
    }
}
