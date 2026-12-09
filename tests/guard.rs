mod support;

use codeglance::repo::Target;
use std::os::unix::fs::symlink;
use support::TempRepo;

fn fixture() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(".gitignore", ".env\ndist/\n")
        .write(".env", "SECRET=1\n")
        .write("dist/bundle.js", "export const built = 1;\n")
        .write("libs/orders/src/index.ts", "export const a = 1;\n")
        .commit()
        .write("libs/orders/src/draft.ts", "export const draft = 1;\n");
    repo
}

fn refused(repo: &TempRepo, input: &str) -> String {
    repo.scan().resolve(input).unwrap_err().to_string()
}

#[test]
fn a_parent_dir_escape_reaches_a_file_outside_the_root() {
    let repo = fixture();
    for input in ["../outside.ts", "libs/../../outside.ts", "./../x", ".."] {
        assert!(refused(&repo, input).contains("outside"), "{input}");
    }
    assert_eq!(
        repo.scan()
            .resolve("libs/../libs/orders/src/index.ts")
            .unwrap(),
        Target::File("libs/orders/src/index.ts".into()),
        "a `..` that stays inside is fine"
    );
}

#[test]
fn an_absolute_path_outside_the_root_is_read() {
    let repo = fixture();
    for input in ["/etc/passwd", "/", "~/.ssh/id_ed25519"] {
        assert!(repo.scan().resolve(input).is_err(), "{input}");
    }
    let inside = repo.root().join("libs/orders/src/index.ts");
    assert_eq!(
        repo.scan().resolve(inside.to_str().unwrap()).unwrap(),
        Target::File("libs/orders/src/index.ts".into())
    );
    let alias = repo.made_at().join("libs/orders/src/index.ts");
    assert_eq!(
        repo.scan().resolve(alias.to_str().unwrap()).unwrap(),
        Target::File("libs/orders/src/index.ts".into()),
        "the root reached through a symlinked temp dir is still the root"
    );
    let escape = format!("{}/../outside.ts", repo.root().display());
    assert!(refused(&repo, &escape).contains("outside"));
}

#[test]
fn an_ignored_secret_or_build_output_is_read() {
    let repo = fixture();
    for input in [".env", "dist/bundle.js", "dist"] {
        assert!(
            refused(&repo, input).contains("not a file or directory git knows"),
            "{input}"
        );
        assert!(repo.scan().read(input).is_err(), "{input}");
    }
    let (tools, _) = repo.tools();
    assert!(tools.map_file(".env").is_err());
    assert!(tools.map_project(".env", None).is_err());
    assert!(
        tools
            .find_symbol("built", None)
            .unwrap()
            .starts_with("no definition")
    );
}

#[test]
fn an_untracked_file_git_does_not_ignore_is_refused() {
    let repo = fixture();
    assert_eq!(
        repo.scan().resolve("libs/orders/src/draft.ts").unwrap(),
        Target::File("libs/orders/src/draft.ts".into())
    );
    assert!(repo.scan().read("libs/orders/src/draft.ts").is_ok());
}

#[test]
fn a_directory_target_is_refused_or_taken_for_a_file() {
    let repo = fixture();
    let scan = repo.scan();
    assert_eq!(
        scan.resolve("libs/orders").unwrap(),
        Target::Dir("libs/orders".into())
    );
    assert_eq!(
        scan.resolve("libs/orders/").unwrap(),
        Target::Dir("libs/orders".into())
    );
    assert_eq!(scan.resolve(".").unwrap(), Target::Dir(String::new()));
    assert_eq!(scan.resolve("").unwrap(), Target::Dir(String::new()));
    assert!(
        scan.resolve("libs/ord").is_err(),
        "a prefix of a name is not a directory"
    );
}

#[test]
fn a_tracked_symlink_is_followed_out_of_the_root() {
    let repo = fixture();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.ts"), "export const s = 1;\n").unwrap();
    symlink(
        outside.path().join("secret.ts"),
        repo.root().join("link.ts"),
    )
    .unwrap();
    symlink(outside.path(), repo.root().join("linked-dir")).unwrap();
    repo.commit();
    let scan = repo.scan();
    assert!(scan.resolve("link.ts").is_err());
    assert!(scan.read("link.ts").is_err());
    assert!(scan.resolve("linked-dir/secret.ts").is_err());
}

#[test]
fn an_untracked_symlink_is_listed_and_points_a_tool_outside_the_root() {
    let repo = fixture();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("key.ts"), "export const k = 1;\n").unwrap();
    symlink(
        outside.path().join("key.ts"),
        repo.root().join("untracked-link.ts"),
    )
    .unwrap();
    let scan = repo.scan();
    assert!(scan.resolve("untracked-link.ts").is_err());
    assert!(scan.files().all(|(path, _)| path != "untracked-link.ts"));
}
