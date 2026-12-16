//! A path names its repository in a folder of repositories: `repo` is not
//! needed, and a path outside the folder, or in another repository than
//! `repo` names, is refused as `repo` outside it is.

mod support;

use codeglance::repo::Root;
use codeglance::review::Review;
use codeglance::roots::{Chosen, Roots};
use codeglance::tools::Tools;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use support::git_in;

struct Folder {
    _dir: tempfile::TempDir,
    root: PathBuf,
    _gone: support::CacheGone,
}

impl Folder {
    /// Two repositories, `one` and `two`, side by side.
    fn new() -> Folder {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let _gone = support::CacheGone::of(&root);
        for name in ["one", "two"] {
            let repo = root.join(name);
            std::fs::create_dir_all(repo.join("src")).unwrap();
            git_in(&repo, &["init", "-q", "-b", "main"]);
            std::fs::write(repo.join("src/m.rs"), format!("pub fn in_{name}() {{}}\n")).unwrap();
            git_in(&repo, &["add", "-A"]);
            git_in(&repo, &["commit", "-q", "--no-verify", "-m", "fixture"]);
        }
        Folder {
            _dir: dir,
            root,
            _gone,
        }
    }

    fn roots(&self) -> Roots {
        let root = Root::find(&self.root).unwrap();
        Roots::new(Some(root.dir()), Tools::standard(&root), None, None)
    }

    fn at(&self, relative: &str) -> String {
        self.root.join(relative).to_str().unwrap().to_owned()
    }
}

fn same(a: &Chosen, b: &Chosen) -> bool {
    Arc::ptr_eq(&a.tools, &b.tools)
}

fn refused(result: anyhow::Result<Chosen>) -> String {
    match result {
        Ok(_) => panic!("was not refused"),
        Err(error) => format!("{error:#}"),
    }
}

/// The repository a chosen one is, by the header its answers carry.
fn header(chosen: &Chosen) -> String {
    chosen.named(Ok(String::new())).unwrap()
}

#[test]
fn a_path_in_the_folder_keeps_the_served_tools_which_see_every_repository() {
    let folder = Folder::new();
    let roots = folder.roots();
    let served = roots.choose(None).unwrap();
    for path in [
        folder.at("two/src/m.rs"),
        "two/src/m.rs".to_owned(),
        folder.at("two"),
        "two".to_owned(),
        "src/not/a/repository/path.rs".to_owned(),
        "not-a-project-name".to_owned(),
        folder.root.to_str().unwrap().to_owned(),
    ] {
        let chosen = roots.choose_at(None, Some(&path)).unwrap();
        assert!(same(&chosen, &served), "{path}");
    }
}

#[test]
fn a_path_outside_the_folder_or_with_dotdot_is_refused_as_repo_is() {
    let folder = Folder::new();
    let roots = folder.roots();
    let outside = tempfile::tempdir().unwrap();
    let said = refused(roots.choose_at(None, Some(outside.path().to_str().unwrap())));
    assert!(
        said.contains("is outside") && said.contains("at or under"),
        "{said}"
    );
    let escaping = format!("{}/two/../../x", folder.root.display());
    assert!(refused(roots.choose_at(None, Some(&escaping))).contains(".."));
    assert!(refused(roots.choose_at(None, Some("two/../../x"))).contains(".."));
    let missing = folder.at("two/missing.rs");
    assert!(refused(roots.choose_at(None, Some(&missing))).contains("does not exist"));
    std::os::unix::fs::symlink(outside.path(), folder.root.join("link")).unwrap();
    let through = format!("{}/link", folder.root.display());
    assert!(refused(roots.choose_at(None, Some(&through))).contains("is outside"));
    assert!(refused(roots.choose_at(None, Some("link"))).contains("is outside"));
    for refused_for_one in [&through, "link"] {
        assert!(
            refused(roots.choose_one(None, Some(refused_for_one))).contains("is outside"),
            "{refused_for_one}"
        );
    }
}

#[test]
fn repo_that_contradicts_the_path_is_an_error_and_one_that_agrees_is_not() {
    let folder = Folder::new();
    let roots = folder.roots();
    let (one, two_file) = (folder.at("one"), folder.at("two/src/m.rs"));
    let said = refused(roots.choose_at(Some(&one), Some(&two_file)));
    assert!(said.contains("contradicts"), "{said}");
    assert!(refused(roots.choose_one(Some(&one), Some(&two_file))).contains("contradicts"));
    assert!(
        roots
            .choose_at(Some(&one), Some(&folder.at("one/src/m.rs")))
            .is_ok()
    );
    assert!(
        roots.choose_at(Some(&one), Some("src/m.rs")).is_ok(),
        "from the repo"
    );
    assert!(
        roots.choose_at(Some(&one), Some("two/src/m.rs")).is_ok(),
        "relative is the repo's own"
    );
    let whole = folder.root.to_str().unwrap();
    assert!(
        roots.choose_at(Some(whole), Some(&two_file)).is_ok(),
        "the folder holds it"
    );
    assert!(roots.choose_at(Some(&one), None).is_ok());
}

#[test]
fn a_review_takes_the_repository_from_the_path_absolute_or_relative() {
    let folder = Folder::new();
    let roots = folder.roots().reviewing(None);
    for path in [
        folder.at("two/src/m.rs"),
        "two/src/m.rs".to_owned(),
        "two".to_owned(),
    ] {
        let chosen = roots.choose_one(None, Some(&path)).unwrap();
        assert_eq!(
            header(&chosen),
            format!("repo: {}\n", folder.at("two")),
            "{path}"
        );
        assert!(chosen.review.is_some(), "{path}");
    }
    let by_repo = roots.choose_one(Some(&folder.at("one")), None).unwrap();
    assert_eq!(header(&by_repo), format!("repo: {}\n", folder.at("one")));
    let both = roots
        .choose_one(Some(&folder.at("two")), Some(&folder.at("two/src")))
        .unwrap();
    assert_eq!(header(&both), format!("repo: {}\n", folder.at("two")));
}

#[test]
fn a_review_with_no_path_or_repo_in_a_folder_lists_the_repositories_to_pick_from() {
    let folder = Folder::new();
    let roots = folder.roots();
    for (repo, path) in [
        (None, None),
        (None, Some("not-a-project-name")),
        (Some(folder.root.to_str().unwrap()), None),
    ] {
        let said = refused(roots.choose_one(repo, path));
        assert!(said.contains("here: one, two"), "{said}");
        assert!(
            said.contains("reads the changes of one repository"),
            "{said}"
        );
    }
}

#[test]
fn a_served_repository_is_not_a_folder_and_its_paths_are_left_alone() {
    let served = support::TempRepo::new();
    served.write("src/a.rs", "pub fn a() {}\n").commit();
    let _gone = support::CacheGone::of(served.root());
    let root = Root::find(served.root()).unwrap();
    let review = Review::standard(served.root().to_path_buf());
    let roots =
        Roots::new(Some(root.dir()), Tools::standard(&root), None, None).reviewing(Some(review));
    let outside = tempfile::tempdir().unwrap();
    let outside = outside.path().to_str().unwrap();
    let chosen = roots.choose_at(None, Some(outside)).unwrap();
    assert!(
        same(&chosen, &roots.choose(None).unwrap()),
        "no routing, no refusal"
    );
    let one = roots.choose_one(None, Some("src/a.rs")).unwrap();
    assert!(same(&one, &chosen) && one.review.is_some());
    assert!(
        roots.choose_one(None, None).is_ok(),
        "no list asked for in one repository"
    );
}

#[test]
fn a_server_serving_nothing_takes_no_path() {
    let nowhere = Roots::new(
        None,
        Tools::nowhere(Path::new("/").to_path_buf()),
        None,
        None,
    );
    assert!(
        nowhere.choose_at(None, Some("/etc")).is_ok(),
        "nothing to route"
    );
    let repo = support::TempRepo::new();
    let named = repo.root().to_str().unwrap();
    assert!(refused(nowhere.choose_at(Some(named), None)).contains("serves none"));
    assert!(refused(nowhere.choose_one(Some(named), Some("/etc"))).contains("serves none"));
}

/// The repository a path leads to is kept in the same least-recently-used
/// map as one named by `repo`: one set of tools, never two.
#[test]
fn the_repository_a_path_leads_to_is_kept_like_one_named_by_repo() {
    let folder = Folder::new();
    let roots = folder.roots();
    let by_path = roots.choose_one(None, Some("two/src/m.rs")).unwrap();
    let by_repo = roots.choose(Some(&folder.at("two"))).unwrap();
    assert!(same(&by_path, &by_repo), "one set of tools");
}
