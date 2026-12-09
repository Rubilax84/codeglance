mod support;

use codeglance::repo::Root;
use codeglance::roots::{CAP, Chosen, Roots};
use codeglance::search::Search;
use codeglance::tools::Tools;
use std::path::Path;
use std::sync::Arc;
use support::{FakeEmbedder, TempRepo, git_in};

const RUST: &str = "pub fn load_orders() {}\n";

fn repo_with(path: &str, text: &str) -> TempRepo {
    let repo = TempRepo::new();
    repo.write(path, text).commit();
    repo
}

fn roots_at(served: &Path, embedder: Option<Arc<FakeEmbedder>>) -> Roots {
    let root = Root::find(served).unwrap();
    let search = embedder
        .clone()
        .map(|embedder| Search::standard(&root, embedder));
    Roots::new(
        Some(root.dir()),
        Tools::standard(&root),
        search,
        embedder.map(|embedder| embedder as Arc<dyn codeglance::embed::Embedder>),
    )
}

fn same(a: &Chosen, b: &Chosen) -> bool {
    Arc::ptr_eq(&a.tools, &b.tools)
}

fn path(repo: &TempRepo) -> String {
    repo.root().to_str().unwrap().to_owned()
}

fn refused(roots: &Roots, repo: &str) -> String {
    match roots.choose(Some(repo)) {
        Ok(_) => panic!("`{repo}` was not refused"),
        Err(error) => format!("{error:#}"),
    }
}

#[test]
fn without_repo_the_served_tools_answer_with_no_header() {
    let served = repo_with("src/a.rs", RUST);
    let roots = roots_at(served.root(), None);
    let chosen = roots.choose(None).unwrap();
    assert!(same(&chosen, &roots.choose(None).unwrap()));
    let answer = chosen
        .named(chosen.tools.find_symbol("load_orders", None))
        .unwrap();
    assert!(!answer.contains("repo:"), "{answer}");
    assert!(answer.contains("src/a.rs"), "{answer}");
}

#[test]
fn the_served_root_by_path_reuses_the_served_tools() {
    let served = repo_with("src/a.rs", RUST);
    served.write("src/deeper/b.rs", RUST).commit();
    let roots = roots_at(served.root(), None);
    let by_default = roots.choose(None).unwrap();
    for alias in [
        path(&served),
        served.made_at().to_str().unwrap().to_owned(),
        served
            .root()
            .join("src/deeper")
            .to_str()
            .unwrap()
            .to_owned(),
    ] {
        let chosen = roots.choose(Some(&alias)).unwrap();
        assert!(same(&chosen, &by_default), "{alias}");
        let answer = chosen.named(Ok("x".into())).unwrap();
        assert_eq!(answer, "x", "no header for the served root");
    }
}

#[test]
fn another_repository_answers_with_its_name_and_paths_relative_to_it() {
    let served = repo_with("src/a.rs", RUST);
    let other = repo_with("lib/other.rs", "pub fn other_thing() {}\n");
    let roots = roots_at(served.root(), None);
    let chosen = roots.choose(Some(&path(&other))).unwrap();
    assert!(!same(&chosen, &roots.choose(None).unwrap()));
    let answer = chosen
        .named(chosen.tools.find_symbol("other_thing", None))
        .unwrap();
    let mut lines = answer.lines();
    assert_eq!(
        lines.next(),
        Some(format!("repo: {}", other.root().display()).as_str())
    );
    assert!(answer.contains("lib/other.rs"), "{answer}");
    assert!(!answer.contains(&other.root().display().to_string().repeat(2)));
    let nothing = chosen.tools.find_symbol("load_orders", None).unwrap();
    assert!(
        !nothing.contains("src/a.rs"),
        "the served repository leaked: {nothing}"
    );
}

#[test]
fn an_error_from_another_repository_names_it_too() {
    let served = repo_with("src/a.rs", RUST);
    let other = repo_with("lib/other.rs", "pub fn other_thing() {}\n");
    let roots = roots_at(served.root(), None);
    let chosen = roots.choose(Some(&path(&other))).unwrap();
    let error = chosen
        .named(chosen.tools.find_symbol("  ", None))
        .unwrap_err();
    let text = format!("{error:#}");
    assert!(
        text.starts_with(&format!("repo: {}", other.root().display())),
        "{text}"
    );
    assert!(text.contains("give a name"), "{text}");
}

#[test]
fn a_folder_of_repositories_is_answered_about_as_one() {
    let served = repo_with("src/a.rs", RUST);
    let folder = tempfile::tempdir().unwrap();
    let _gone = support::CacheGone::of(folder.path());
    for (name, text) in [
        ("one", "pub fn in_one() {}\n"),
        ("two", "pub fn in_two() {}\n"),
    ] {
        let dir = folder.path().join(name);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        git_in(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("src/m.rs"), text).unwrap();
        git_in(&dir, &["add", "-A"]);
        git_in(&dir, &["commit", "-q", "--no-verify", "-m", "fixture"]);
    }
    let roots = roots_at(served.root(), None);
    let chosen = roots.choose(Some(folder.path().to_str().unwrap())).unwrap();
    let answer = chosen
        .named(chosen.tools.find_symbol("in_two", None))
        .unwrap();
    assert!(answer.starts_with("repo: "), "{answer}");
    assert!(answer.contains("two/src/m.rs"), "{answer}");
}

#[test]
fn a_relative_path_a_dotdot_and_a_missing_or_foreign_directory_are_refused() {
    let served = repo_with("src/a.rs", RUST);
    let roots = roots_at(served.root(), None);
    assert!(refused(&roots, "some/repo").contains("absolute"));
    assert!(refused(&roots, "").contains("absolute"));
    let dotdot = format!("{}/src/../src", served.root().display());
    assert!(refused(&roots, &dotdot).contains(".."));
    let missing = format!("{}/not-there", served.root().display());
    assert!(refused(&roots, &missing).contains("does not exist"));
    let empty = tempfile::tempdir().unwrap();
    let text = refused(&roots, empty.path().to_str().unwrap());
    assert!(text.contains("is not inside a git repository"), "{text}");
}

#[test]
fn other_repositories_are_reused_before_the_cap_and_the_oldest_goes_past_it() {
    let served = repo_with("src/a.rs", RUST);
    let roots = roots_at(served.root(), None);
    let others: Vec<TempRepo> = (0..=CAP)
        .map(|n| repo_with("src/m.rs", &format!("pub fn f{n}() {{}}\n")))
        .collect();
    let first: Vec<Chosen> = others[..CAP]
        .iter()
        .map(|repo| roots.choose(Some(&path(repo))).unwrap())
        .collect();
    for (repo, chosen) in others[..CAP].iter().zip(&first) {
        assert!(
            same(chosen, &roots.choose(Some(&path(repo))).unwrap()),
            "reused"
        );
    }
    // Order, oldest first: 0 1 2 3. Asking about 1 again makes it 0 2 3 1,
    // and a fifth repository drops 0.
    roots.choose(Some(&path(&others[1]))).unwrap();
    roots.choose(Some(&path(&others[CAP]))).unwrap();
    assert!(
        !same(&first[0], &roots.choose(Some(&path(&others[0]))).unwrap()),
        "the oldest was dropped and is built again"
    );
    // Building 0 again dropped 2, the oldest by then; 1 was kept.
    assert!(same(
        &first[1],
        &roots.choose(Some(&path(&others[1]))).unwrap()
    ));
}

#[test]
fn another_root_is_searched_with_the_embedder_already_loaded_or_not_at_all() {
    let served = repo_with("src/a.rs", RUST);
    let other = repo_with("lib/other.rs", "pub fn rotate_the_orders() {}\n");
    let with = roots_at(served.root(), Some(FakeEmbedder::new("fake")));
    let chosen = with.choose(Some(&path(&other))).unwrap();
    let found = chosen
        .named(
            chosen
                .search
                .as_ref()
                .unwrap()
                .search("rotate the orders", None),
        )
        .unwrap();
    assert!(found.starts_with("repo: "), "{found}");
    assert!(found.contains("lib/other.rs"), "{found}");
    assert!(!found.contains("src/a.rs"), "{found}");

    let without = roots_at(served.root(), None);
    assert!(
        without
            .choose(Some(&path(&other)))
            .unwrap()
            .search
            .is_none()
    );
    assert!(!without.searches());
    assert!(with.searches());
}
