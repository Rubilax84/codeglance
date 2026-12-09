mod support;

use support::TempRepo;

#[test]
fn an_edit_not_yet_staged_is_answered_from_the_committed_outline() {
    let repo = TempRepo::new();
    repo.write("src/cart.ts", "export function total() {}\n")
        .commit();
    let (tools, _) = repo.tools();
    assert!(
        tools
            .map_file("src/cart.ts")
            .unwrap()
            .contains("function total")
    );
    repo.write(
        "src/cart.ts",
        "export function total() {}\n\nexport class Cart {\n  add() {}\n}\n",
    );
    let after = tools.map_file("src/cart.ts").unwrap();
    assert!(after.contains("export class Cart L3-5"), "{after}");
    assert!(after.ends_with("5 lines"));
    assert!(
        tools
            .find_symbol("Cart", None)
            .unwrap()
            .starts_with("src/cart.ts:3  class  Cart")
    );
    repo.git(&["add", "src/cart.ts"]);
    assert!(
        tools
            .map_file("src/cart.ts")
            .unwrap()
            .contains("class Cart"),
        "staged too"
    );
}

#[test]
fn a_staged_file_edited_again_is_answered_from_the_staged_blob() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export const one = 1;\n").commit();
    repo.write("a.ts", "export const two = 2;\n");
    repo.git(&["add", "a.ts"]);
    repo.write("a.ts", "export const three = 3;\n");
    let (tools, _) = repo.tools();
    assert!(tools.map_file("a.ts").unwrap().contains("const three"));
}

#[test]
fn a_new_untracked_file_is_missing_and_a_deleted_one_is_still_listed() {
    let repo = TempRepo::new();
    repo.write("src/old.ts", "export const old = 1;\n").commit();
    let (tools, _) = repo.tools();
    repo.write("src/new.ts", "export const fresh = 1;\n");
    std::fs::remove_file(repo.root().join("src/old.ts")).unwrap();
    assert_eq!(
        tools.map_project("src", None).unwrap(),
        "dir src  1 files\nnew.ts  1  const fresh L1-1"
    );
    assert!(tools.map_file("src/old.ts").is_err());
}
