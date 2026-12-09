//! A git worktree under the main checkout (`.worktrees/x`) is a repository
//! of its own to the tools: find_symbol, map_file and search_code run there
//! answer from its files, never from the main checkout's or a sibling
//! worktree's, even with every cache under one home.

mod support;

use codeglance::repo::Root;
use codeglance::search::Search;
use serde_json::json;
use std::path::{Path, PathBuf};
use support::mcp_client::Client;
use support::{CacheGone, FakeEmbedder, TempRepo, git_in};

/// The main checkout, with worktrees `x` and `y` under `.worktrees`: `x`
/// deletes a file of main's, adds one and edits another without
/// committing; `y` adds one of its own.
fn checkouts() -> (TempRepo, PathBuf, PathBuf) {
    let main = TempRepo::new();
    main.write(
        "src/shared.ts",
        "export function sharedTotal() {\n  return 1;\n}\n",
    )
    .write(
        "src/gone.ts",
        "export function archiveMainLedger() {\n  return ledger.archive();\n}\n",
    )
    .commit();
    let x = main.root().join(".worktrees/x");
    let y = main.root().join(".worktrees/y");
    main.git(&["worktree", "add", "-q", ".worktrees/x", "-b", "x"]);
    main.git(&["worktree", "add", "-q", ".worktrees/y", "-b", "y"]);
    std::fs::remove_file(x.join("src/gone.ts")).unwrap();
    std::fs::write(
        x.join("src/x.ts"),
        "export function chargeWorktreeInvoice() {\n  return invoice.charge();\n}\n",
    )
    .unwrap();
    git_in(&x, &["add", "-A"]);
    git_in(&x, &["commit", "-q", "--no-verify", "-m", "x"]);
    std::fs::write(
        x.join("src/shared.ts"),
        "export function sharedTotal() {\n  return 1;\n}\nexport function editedInX() {}\n",
    )
    .unwrap();
    std::fs::write(
        y.join("src/y.ts"),
        "export function shipSiblingParcel() {\n  return parcel.ship();\n}\n",
    )
    .unwrap();
    git_in(&y, &["add", "-A"]);
    git_in(&y, &["commit", "-q", "--no-verify", "-m", "y"]);
    (main, x, y)
}

/// A server started in `dir`, its caches and board under `home`.
fn server(dir: &Path, home: &Path) -> Client {
    let mut client = Client::spawn(
        dir,
        &dir.join("no-model.mlpackage"),
        Some(home),
        tempfile::tempdir().unwrap(),
    );
    client.initialize();
    client
}

/// Where `name` is defined, as the server in `client` lists it.
fn found(client: &mut Client, id: u64, name: &str) -> String {
    let (failed, text) = client.call(id, "find_symbol", json!({ "name": name }));
    assert!(!failed, "{text}");
    text
}

#[test]
fn find_symbol_and_map_file_in_a_worktree_answer_from_its_own_files() {
    let (main, x, y) = checkouts();
    let home = tempfile::tempdir().unwrap();
    // The main checkout and the sibling are asked first, so their caches
    // are there to be wrongly taken.
    let mut at_main = server(main.root(), home.path());
    assert!(found(&mut at_main, 2, "archiveMainLedger").contains("src/gone.ts"));
    assert!(!found(&mut at_main, 3, "editedInX").contains("shared.ts"));
    assert!(!found(&mut at_main, 4, "chargeWorktreeInvoice").contains("x.ts"));
    let mut at_y = server(&y, home.path());
    assert!(found(&mut at_y, 2, "shipSiblingParcel").contains("src/y.ts"));
    let mut at_x = server(&x, home.path());
    for (id, name, file) in [
        (2, "chargeWorktreeInvoice", "src/x.ts"),
        (3, "editedInX", "src/shared.ts"),
        (4, "sharedTotal", "src/shared.ts"),
    ] {
        let text = found(&mut at_x, id, name);
        assert!(text.contains(file), "{name}: {text}");
        assert!(!text.contains(".worktrees"), "{name}: {text}");
    }
    for (id, name) in [(5, "archiveMainLedger"), (6, "shipSiblingParcel")] {
        let text = found(&mut at_x, id, name);
        assert!(!text.contains(".ts"), "{name} is not in x: {text}");
    }
    let (failed, outline) = at_x.call(7, "map_file", json!({"path": "src/shared.ts"}));
    assert!(!failed && outline.contains("editedInX"), "{outline}");
    let (_, gone) = at_x.call(8, "map_file", json!({"path": "src/gone.ts"}));
    assert!(!gone.contains("archiveMainLedger"), "{gone}");
    let (failed, outline) = at_main.call(9, "map_file", json!({"path": "src/shared.ts"}));
    assert!(!failed && !outline.contains("editedInX"), "{outline}");
    let mut in_src = server(&x.join("src"), home.path());
    let text = found(&mut in_src, 2, "editedInX");
    assert!(text.contains("src/shared.ts"), "{text}");
    assert!(!found(&mut in_src, 3, "archiveMainLedger").contains(".ts"));
    for client in [at_main, at_y, at_x, in_src] {
        client.finish();
    }
}

#[test]
fn search_code_in_a_worktree_searches_its_own_files() {
    let (main, x, y) = checkouts();
    let _gone = [main.root(), &x, &y].map(CacheGone::of);
    let search = |dir: &Path| {
        let root = Root::find(dir).unwrap();
        assert_eq!(root.dir(), std::fs::canonicalize(dir).unwrap());
        Search::standard(&root, FakeEmbedder::new("fake"))
    };
    let at_main = search(main.root())
        .search("archive the ledger", None)
        .unwrap();
    assert!(at_main.contains("src/gone.ts"), "{at_main}");
    assert!(!at_main.contains("x.ts"), "{at_main}");
    let at_y = search(&y).search("ship the parcel", None).unwrap();
    assert!(at_y.contains("src/y.ts"), "{at_y}");
    let at_x = search(&x).search("charge the invoice", None).unwrap();
    assert!(
        at_x.starts_with("src/x.ts:1-3  function  chargeWorktreeInvoice"),
        "{at_x}"
    );
    for absent in ["gone.ts", "y.ts", ".worktrees"] {
        assert!(!at_x.contains(absent), "{absent}: {at_x}");
    }
}

#[test]
fn a_worktree_embeds_only_the_files_the_main_checkout_did_not() {
    let (main, x, y) = checkouts();
    let _gone = [main.root(), &x, &y].map(CacheGone::of);
    let index = |dir: &Path| {
        let embedder = FakeEmbedder::new("fake-shared");
        let search = Search::standard(&Root::find(dir).unwrap(), embedder.clone());
        let report = search.index(None, &mut |_, _| {}).unwrap();
        (report, embedder)
    };
    let (at_main, _) = index(main.root());
    assert_eq!((at_main.files, at_main.embedded), (2, 2), "{at_main:?}");
    // y holds main's two files unchanged and one of its own.
    let (at_y, embedder) = index(&y);
    assert_eq!((at_y.files, at_y.embedded), (3, 1), "{at_y:?}");
    assert!(embedder.texts() > 0);
    // x deleted gone.ts, added x.ts and edited shared.ts: both are new
    // content, and nothing of y's is.
    let (at_x, _) = index(&x);
    assert_eq!((at_x.files, at_x.embedded), (2, 2), "{at_x:?}");
    let (again, embedder) = index(&y);
    assert_eq!((again.embedded, embedder.texts()), (0, 0), "{again:?}");
}

#[test]
fn the_shared_cache_is_the_main_checkout_s_the_bare_repository_s_or_its_own() {
    use codeglance::cache_dir::CacheDir;
    use codeglance::repo::shared_cache;
    let folder = |cache: CacheDir| cache.path().unwrap().to_path_buf();
    let (main, x, _y) = checkouts();
    let own = folder(CacheDir::of(main.root()));
    assert_eq!(folder(shared_cache(main.root())), own, "the main checkout");
    assert_eq!(folder(shared_cache(&x)), own, "a worktree of it");
    let outside = tempfile::tempdir().unwrap();
    assert_eq!(
        folder(shared_cache(outside.path())),
        folder(CacheDir::of(outside.path())),
        "git cannot say: its own"
    );
    let bare = outside.path().join("bare.git");
    git_in(
        main.root(),
        &["clone", "-q", "--bare", ".", bare.to_str().unwrap()],
    );
    let tree = outside.path().join("tree");
    git_in(
        &bare,
        &["worktree", "add", "-q", tree.to_str().unwrap(), "-b", "t"],
    );
    assert_eq!(
        folder(shared_cache(&tree)),
        folder(CacheDir::of(&bare)),
        "a bare repository's worktree"
    );
}
