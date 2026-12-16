//! The tools over MCP from a folder of repositories: a path says the
//! repository, so `repo` is optional, and `repo` against the path is an error.

mod support;

use serde_json::json;
use support::git_in;
use support::mcp_client::Client;

#[test]
fn every_tool_takes_a_path_for_the_repository_and_refuses_one_that_contradicts_repo() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    for name in ["one", "two"] {
        let repo = root.join(name);
        std::fs::create_dir_all(repo.join("src")).unwrap();
        git_in(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("src/m.rs"), format!("pub fn in_{name}() {{}}\n")).unwrap();
        git_in(&repo, &["add", "-A"]);
        git_in(&repo, &["commit", "-q", "--no-verify", "-m", "fixture"]);
        std::fs::write(
            repo.join("src/m.rs"),
            format!("pub fn changed_{name}() {{}}\n"),
        )
        .unwrap();
    }
    let _gone = support::CacheGone::of(&root);
    let two = root.join("two");
    let mut client = Client::outside(&root);
    client.initialize();

    let relative = client.call(2, "map_file", json!({"path": "two/src/m.rs"}));
    assert!(
        !relative.0 && relative.1.contains("changed_two"),
        "{relative:?}"
    );
    let absolute = client.call(3, "map_file", json!({"path": two.join("src/m.rs")}));
    assert_eq!(relative, absolute);
    let target = client.call(4, "map_project", json!({"target": two}));
    assert!(!target.0 && target.1.contains("src/m.rs"), "{target:?}");
    let found = client.call(
        5,
        "find_symbol",
        json!({"names": ["changed_one"], "target": "one/src"}),
    );
    assert!(!found.0 && found.1.contains("one/src/m.rs"), "{found:?}");

    let elsewhere = tempfile::tempdir().unwrap();
    let outside = client.call(
        6,
        "map_file",
        json!({"path": elsewhere.path().join("x.rs")}),
    );
    assert!(
        outside.0 && outside.1.contains("does not exist"),
        "{outside:?}"
    );
    let outside = client.call(7, "map_project", json!({"target": elsewhere.path()}));
    assert!(outside.0 && outside.1.contains("is outside"), "{outside:?}");

    let contradicts = client.call(
        8,
        "map_file",
        json!({"path": two.join("src/m.rs"), "repo": root.join("one")}),
    );
    assert!(
        contradicts.0 && contradicts.1.contains("contradicts"),
        "{contradicts:?}"
    );
    let agrees = client.call(9, "map_file", json!({"path": "src/m.rs", "repo": two}));
    assert!(!agrees.0 && agrees.1.contains("changed_two"), "{agrees:?}");

    let review = client.call(
        10,
        "review_diff",
        json!({"ref": "HEAD", "path": "two/src/m.rs"}),
    );
    assert!(!review.0, "{review:?}");
    assert!(
        review.1.starts_with(&format!("repo: {}", two.display())),
        "{review:?}"
    );
    assert!(review.1.contains("changed_two"), "{review:?}");
    assert!(!review.1.contains("changed_one"), "{review:?}");
    let by_repo = client.call(11, "review_diff", json!({"ref": "HEAD", "repo": two}));
    assert_eq!(review, by_repo);
    let lonely = client.call(12, "review_diff", json!({"ref": "HEAD"}));
    assert!(
        lonely.0 && lonely.1.ends_with("here: one, two"),
        "{lonely:?}"
    );
    let uses = client.call(13, "find_uses", json!({"names": ["changed_two"]}));
    assert!(uses.0 && uses.1.ends_with("here: one, two"), "{uses:?}");
    let uses = client.call(
        14,
        "find_uses",
        json!({"names": ["changed_two"], "repo": two}),
    );
    assert!(!uses.0 && uses.1.starts_with("repo: "), "{uses:?}");
    client.finish();
}

/// An agent without `SessionEnd` ends its work with one `release`.
#[test]
fn one_release_with_no_files_covers_every_repository_of_the_folder() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    for name in ["one", "two"] {
        let repo = root.join(name);
        std::fs::create_dir_all(repo.join("src")).unwrap();
        git_in(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("src/m.rs"), "pub fn m() {}\n").unwrap();
    }
    let _gone = support::CacheGone::of(&root);
    let mut client = Client::outside(&root);
    let instructions = client.initialize();
    assert!(
        instructions.contains("covers every repository"),
        "{instructions}"
    );
    let claimed = client.call(
        2,
        "claim",
        json!({"files": ["one/src/m.rs", "two/src/m.rs"], "why": "both"}),
    );
    assert!(!claimed.0, "{claimed:?}");
    assert!(
        claimed.1.contains("Claimed one/src/m.rs, two/src/m.rs"),
        "{claimed:?}"
    );
    let released = client.call(3, "release", json!({}));
    assert!(!released.0, "{released:?}");
    assert!(
        released.1.contains("one: Released all your claims."),
        "{released:?}"
    );
    assert!(
        released.1.contains("two: Released all your claims."),
        "{released:?}"
    );
    let again = client.call(4, "release", json!({}));
    assert!(
        again.1.ends_with("You hold no claims: nothing released."),
        "{again:?}"
    );
    client.finish();
}
