//! What a commit takes that the line itself stages or names: new files a
//! `git add` before it stages, the staged changes beside `-i`'s paths, and
//! a pathspec file's paths.

use super::Place;
use std::fs;

#[test]
fn a_new_file_a_git_add_before_it_stages_is_taken_whole() {
    let place = Place::new();
    place.claim("codex 9", "b.ts");
    fs::write(place.root.join("b.ts"), "export const b = 1;\n").unwrap();
    assert!(
        place.refusal("git add b.ts && git commit -m x").is_some(),
        "added by name"
    );
    assert!(
        place.refusal("git add -A && git commit -m y").is_some(),
        "added with every file"
    );
    assert!(
        place.refusal("git add . && git commit -m z").is_some(),
        "added with its folder"
    );
    assert_eq!(
        place.refusal("git add -u && git commit -m w"),
        None,
        "-u stages no new file"
    );
    assert_eq!(
        place.refusal("git commit -am v"),
        None,
        "-a commits no new file"
    );
}

#[test]
fn include_takes_the_staged_changes_with_its_paths() {
    let place = Place::new();
    place.claim("codex 9", "a.ts#Cart.total");
    place.change("return 1;", "return 2;");
    place.git(&["add", "a.ts"]);
    fs::write(place.root.join("c.ts"), "export const c = 1;\n").unwrap();
    place.git(&["add", "c.ts"]);
    place.git(&["commit", "-q", "-m", "c", "--", "c.ts"]);
    fs::write(place.root.join("c.ts"), "export const c = 2;\n").unwrap();
    assert!(place.refusal("git commit -i c.ts -m x").is_some(), "-i");
    assert_eq!(
        place.refusal("git commit c.ts -m y"),
        None,
        "only c.ts, without the staged a.ts"
    );
}

#[test]
fn a_pathspec_file_s_paths_are_taken_and_one_on_stdin_lets_the_commit_run() {
    let place = Place::new();
    place.claim("codex 9", "a.ts#Cart.total");
    place.change("return 1;", "return 2;");
    fs::write(place.root.join("list"), "a.ts\n").unwrap();
    assert!(
        place
            .refusal("git commit --pathspec-from-file list -m x")
            .is_some()
    );
    assert_eq!(
        place.refusal("git commit --pathspec-from-file - -m y < list"),
        None
    );
}
