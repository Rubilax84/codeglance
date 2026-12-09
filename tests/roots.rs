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

/// A repository of its own at `name` inside the served one, holding `text`
/// at `file`, kept out of the served one's status.
fn nested(served: &TempRepo, name: &str, file: &str, text: &str) -> std::path::PathBuf {
    let dir = served.root().join(name);
    std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
    git_in(&dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join(file), text).unwrap();
    git_in(&dir, &["add", "-A"]);
    git_in(&dir, &["commit", "-q", "--no-verify", "-m", "fixture"]);
    let exclude = served.root().join(".git/info/exclude");
    let mut excluded = std::fs::read_to_string(&exclude).unwrap_or_default();
    excluded.push_str(&format!("/{name}/\n"));
    std::fs::write(exclude, excluded).unwrap();
    dir
}

fn text(dir: &Path) -> &str {
    dir.to_str().unwrap()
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
    let _gone = support::CacheGone::of(served.root());
    let other = nested(
        &served,
        "other",
        "lib/other.rs",
        "pub fn other_thing() {}\n",
    );
    let roots = roots_at(served.root(), None);
    let chosen = roots.choose(Some(text(&other))).unwrap();
    assert!(!same(&chosen, &roots.choose(None).unwrap()));
    let answer = chosen
        .named(chosen.tools.find_symbol("other_thing", None))
        .unwrap();
    let mut lines = answer.lines();
    assert_eq!(
        lines.next(),
        Some(format!("repo: {}", other.display()).as_str())
    );
    assert!(answer.contains("lib/other.rs"), "{answer}");
    assert!(!answer.contains(&other.display().to_string().repeat(2)));
    let nothing = chosen.tools.find_symbol("load_orders", None).unwrap();
    assert!(
        !nothing.contains("src/a.rs"),
        "the served repository leaked: {nothing}"
    );
}

#[test]
fn an_error_from_another_repository_names_it_too() {
    let served = repo_with("src/a.rs", RUST);
    let _gone = support::CacheGone::of(served.root());
    let other = nested(
        &served,
        "other",
        "lib/other.rs",
        "pub fn other_thing() {}\n",
    );
    let roots = roots_at(served.root(), None);
    let chosen = roots.choose(Some(text(&other))).unwrap();
    let error = chosen
        .named(chosen.tools.find_symbol("  ", None))
        .unwrap_err();
    let text = format!("{error:#}");
    assert!(
        text.starts_with(&format!("repo: {}", other.display())),
        "{text}"
    );
    assert!(text.contains("give a name"), "{text}");
}

/// A folder of repositories that became part of a repository above it
/// after the server started leads `repo` out of it: what holds the folder
/// asked about is checked too, not only the folder.
#[test]
fn a_repository_found_above_the_served_folder_is_refused() {
    let outer = tempfile::tempdir().unwrap();
    let folder = outer.path().join("folder");
    let one = folder.join("one");
    std::fs::create_dir_all(&one).unwrap();
    git_in(&one, &["init", "-q", "-b", "main"]);
    std::fs::create_dir(folder.join("loose")).unwrap();
    let _gone = support::CacheGone::of(&folder);
    let roots = roots_at(&folder, None);
    git_in(outer.path(), &["init", "-q", "-b", "main"]);
    let said = refused(&roots, text(&folder.join("loose")));
    assert!(said.contains("is outside"), "{said}");
}

/// A server started in a folder of repositories answers about one of
/// them by `repo`, with paths relative to it.
#[test]
fn in_a_folder_of_repositories_repo_names_one_of_them() {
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
    let roots = roots_at(folder.path(), None);
    let whole = roots.choose(None).unwrap();
    let all = whole.tools.find_symbol("in_two", None).unwrap();
    assert!(all.contains("two/src/m.rs"), "{all}");
    let two = folder.path().join("two");
    let chosen = roots.choose(Some(text(&two))).unwrap();
    let answer = chosen
        .named(chosen.tools.find_symbol("in_two", None))
        .unwrap();
    assert!(answer.starts_with("repo: "), "{answer}");
    assert!(answer.contains("\nsrc/m.rs"), "{answer}");
}

/// A repository elsewhere on the machine is refused, by its path or
/// through a symlink inside the served one; and a server in no repository
/// takes none.
#[test]
fn a_repository_outside_the_served_folder_is_refused() {
    let served = repo_with("src/a.rs", RUST);
    let _gone = support::CacheGone::of(served.root());
    let outside = repo_with("lib/secret.rs", "pub fn secret() {}\n");
    let roots = roots_at(served.root(), None);
    let said = refused(&roots, &path(&outside));
    assert!(
        said.contains("is outside") && said.contains("at or under it"),
        "{said}"
    );
    std::os::unix::fs::symlink(outside.root(), served.root().join("link")).unwrap();
    let link = served.root().join("link");
    assert!(refused(&roots, text(&link)).contains("is outside"));
    let homeless = Roots::new(
        None,
        Tools::nowhere(served.root().to_path_buf()),
        None,
        None,
    );
    assert!(refused(&homeless, &path(&served)).contains("serves none"));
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
    let empty = served.root().join("empty");
    std::fs::create_dir(&empty).unwrap();
    std::fs::write(served.root().join(".git/info/exclude"), "/empty/\n").unwrap();
    assert!(
        roots.choose(Some(text(&empty))).is_ok(),
        "the served repository's own folder"
    );
}

#[test]
fn other_repositories_are_reused_before_the_cap_and_the_oldest_goes_past_it() {
    let served = repo_with("src/a.rs", RUST);
    let _gone = support::CacheGone::of(served.root());
    let roots = roots_at(served.root(), None);
    let others: Vec<String> = (0..=CAP)
        .map(|n| {
            let dir = nested(
                &served,
                &format!("r{n}"),
                "src/m.rs",
                &format!("pub fn f{n}() {{}}\n"),
            );
            text(&dir).to_owned()
        })
        .collect();
    let first: Vec<Chosen> = others[..CAP]
        .iter()
        .map(|repo| roots.choose(Some(repo)).unwrap())
        .collect();
    for (repo, chosen) in others[..CAP].iter().zip(&first) {
        assert!(same(chosen, &roots.choose(Some(repo)).unwrap()), "reused");
    }
    // Order, oldest first: 0 1 2 3. Asking about 1 again makes it 0 2 3 1,
    // and a fifth repository drops 0.
    roots.choose(Some(&others[1])).unwrap();
    roots.choose(Some(&others[CAP])).unwrap();
    assert!(
        !same(&first[0], &roots.choose(Some(&others[0])).unwrap()),
        "the oldest was dropped and is built again"
    );
    // Building 0 again dropped 2, the oldest by then; 1 was kept.
    assert!(same(&first[1], &roots.choose(Some(&others[1])).unwrap()));
}

#[test]
fn another_root_is_searched_with_the_embedder_already_loaded_or_not_at_all() {
    let served = repo_with("src/a.rs", RUST);
    let _gone = support::CacheGone::of(served.root());
    let other = nested(
        &served,
        "other",
        "lib/other.rs",
        "pub fn rotate_the_orders() {}\n",
    );
    let with = roots_at(served.root(), Some(FakeEmbedder::new("fake")));
    let chosen = with.choose(Some(text(&other))).unwrap();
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
    assert!(without.choose(Some(text(&other))).unwrap().search.is_none());
    assert!(!without.searches());
    assert!(with.searches());
}
