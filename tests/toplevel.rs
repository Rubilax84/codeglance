//! The repository that holds a folder is found by looking for `.git`, and
//! says what git itself says.

mod support;

use codeglance::repo::Repo;
use std::fs;
use std::path::{Path, PathBuf};
use support::{TempRepo, git_in};

fn git_says(dir: &Path) -> PathBuf {
    PathBuf::from(git_in(dir, &["rev-parse", "--show-toplevel"]).trim_end())
}

#[test]
fn a_folder_deep_inside_names_the_top_level_git_names() {
    let repo = TempRepo::new();
    repo.write("src/app/a.ts", "export const a = 1;\n");
    let deep = repo.root().join("src/app");
    assert_eq!(Repo::toplevel(&deep).unwrap(), git_says(&deep));
    assert_eq!(Repo::toplevel(repo.root()).unwrap(), repo.root());
}

/// On macOS the temp folder is reached through a symlink; git answers with
/// the real path, and so does the lookup.
#[test]
fn a_path_through_a_symlink_names_the_real_top_level() {
    let repo = TempRepo::new();
    let outside = tempfile::tempdir().unwrap();
    let link = outside.path().join("link");
    std::os::unix::fs::symlink(repo.root(), &link).unwrap();
    assert_eq!(Repo::toplevel(&link).unwrap(), repo.root());
    assert_eq!(Repo::toplevel(repo.made_at()).unwrap(), repo.root());
}

#[test]
fn inside_the_git_directory_there_is_no_repository() {
    let repo = TempRepo::new();
    assert!(Repo::toplevel(&repo.root().join(".git")).is_err());
    assert!(Repo::toplevel(&repo.root().join(".git/refs")).is_err());
}

#[test]
fn a_folder_in_no_repository_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let error = Repo::toplevel(dir.path()).unwrap_err().to_string();
    assert!(error.contains("is not inside a git repository"), "{error}");
    assert!(Repo::toplevel(&dir.path().join("missing")).is_err());
}

/// A worktree has a `.git` file pointing at the shared directory.
#[test]
fn a_worktree_is_its_own_top_level() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export const a = 1;\n").commit();
    let place = tempfile::tempdir().unwrap();
    let tree = place.path().join("tree");
    repo.git(&["worktree", "add", "-q", tree.to_str().unwrap()]);
    fs::create_dir(tree.join("src")).unwrap();
    let inside = tree.join("src");
    assert_eq!(Repo::toplevel(&inside).unwrap(), git_says(&inside));
    assert_eq!(
        Repo::toplevel(&inside).unwrap(),
        fs::canonicalize(&tree).unwrap()
    );
}

/// Something called `.git` that git would not take for a repository - an
/// empty folder, a file of other text - is passed over for the one above.
#[test]
fn a_stray_git_entry_is_passed_over() {
    let repo = TempRepo::new();
    let empty = repo.root().join("vendored");
    fs::create_dir_all(empty.join(".git")).unwrap();
    assert_eq!(Repo::toplevel(&empty).unwrap(), repo.root());
    let noted = repo.root().join("noted");
    fs::create_dir_all(&noted).unwrap();
    fs::write(noted.join(".git"), "not a pointer\n").unwrap();
    assert_eq!(Repo::toplevel(&noted).unwrap(), repo.root());
}

/// A nested repository is the nearest one, as git says.
#[test]
fn the_nearest_repository_wins() {
    let outer = TempRepo::new();
    let inner = outer.root().join("inner");
    fs::create_dir_all(&inner).unwrap();
    git_in(&inner, &["init", "-q", "-b", "main"]);
    assert_eq!(Repo::toplevel(&inner).unwrap(), git_says(&inner));
    assert_eq!(Repo::toplevel(&inner).unwrap(), inner);
}
