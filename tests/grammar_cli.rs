//! `codeglance grammar` and a `.cs` file through the binary, the grammar
//! folder set by `CODEGLANCE_GRAMMARS`. With `CODEGLANCE_CSHARP_LIBRARY`
//! naming a library `scripts/build-grammars.sh csharp` built, the library
//! is also installed, outlines, and is refused once a byte of it changed.

#![cfg(unix)]

mod support;

use codeglance::grammar::manifest::{Manifest, PLATFORM};
use codeglance::grammar::store::GRAMMARS_ENV;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use support::TempRepo;

const LIBRARY_ENV: &str = "CODEGLANCE_CSHARP_LIBRARY";
const CART: &str = "namespace Shop;\n\npublic class Cart\n{\n    public int Total() => 0;\n}\n";

fn codeglance(repo: &TempRepo, grammars: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .env(GRAMMARS_ENV, grammars)
        .env("HOME", repo.root())
        .current_dir(repo.root())
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn built_here() -> bool {
    Manifest::builtin()
        .entry("csharp")
        .unwrap()
        .build(PLATFORM)
        .is_some()
}

fn fixture() -> (TempRepo, tempfile::TempDir) {
    let repo = TempRepo::new();
    repo.write("Cart.cs", CART)
        .write("a.ts", "export const a = 1;\n")
        .commit();
    (repo, tempfile::tempdir().unwrap())
}

#[test]
fn without_the_grammar_a_cs_file_says_how_to_install_it() {
    let (repo, grammars) = fixture();
    let out = codeglance(&repo, grammars.path(), &["file", "Cart.cs"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let expected = match built_here() {
        true => "6 lines\nC# is not installed: codeglance grammar add csharp\n",
        false => "6 lines\nC# is not available for this platform\n",
    };
    assert_eq!(stdout(&out), expected);
    let ts = codeglance(&repo, grammars.path(), &["file", "a.ts"]);
    assert_eq!(stdout(&ts), "export const a L1-1\n1 lines\n");
}

#[test]
fn list_add_of_a_bad_file_and_remove_of_nothing() {
    let (repo, grammars) = fixture();
    let list = stdout(&codeglance(&repo, grammars.path(), &["grammar", "list"]));
    assert!(
        list.starts_with(&format!("grammars in {}", grammars.path().display())),
        "{list}"
    );
    if built_here() {
        assert!(
            list.contains("csharp (C#: .cs): not installed: codeglance grammar add csharp"),
            "{list}"
        );
    }
    let bad = repo.root().join("bad.dylib");
    fs::write(&bad, b"not the library").unwrap();
    let add = codeglance(
        &repo,
        grammars.path(),
        &["grammar", "add", "csharp", "--from", bad.to_str().unwrap()],
    );
    assert!(!add.status.success());
    let refusal = stderr(&add);
    assert!(
        refusal.contains("nothing was installed")
            || refusal.contains("not available for this platform"),
        "{refusal}"
    );
    assert_eq!(
        fs::read_dir(grammars.path()).unwrap().count(),
        0,
        "nothing left behind"
    );
    let remove = codeglance(&repo, grammars.path(), &["grammar", "remove", "csharp"]);
    assert!(!remove.status.success());
    assert!(stderr(&remove).contains("C# is not installed"));
    let unknown = codeglance(&repo, grammars.path(), &["grammar", "add", "kotlin"]);
    assert!(stderr(&unknown).contains("no grammar for `kotlin`"));
}

#[test]
fn the_built_library_installs_outlines_and_is_refused_once_changed() {
    let Some(built) = std::env::var_os(LIBRARY_ENV) else {
        eprintln!("skipped: set {LIBRARY_ENV} to a library scripts/build-grammars.sh built");
        return;
    };
    let (repo, grammars) = fixture();
    let add = codeglance(
        &repo,
        grammars.path(),
        &[
            "grammar",
            "add",
            "csharp",
            "--from",
            built.to_str().unwrap(),
        ],
    );
    assert!(add.status.success(), "{}", stderr(&add));
    let installed = grammars
        .path()
        .join(Manifest::builtin().entry("csharp").unwrap().file_name());
    assert_eq!(
        stdout(&add),
        format!("C# installed: {}\n", installed.display())
    );
    assert_eq!(
        stdout(&codeglance(&repo, grammars.path(), &["file", "Cart.cs"])),
        "mod Shop L1-6\n  export class Cart L3-6\n    export method Total L5-5\n6 lines\n"
    );
    let read = stdout(&codeglance(&repo, grammars.path(), &["read", "Cart.Total"]));
    assert!(read.contains("public int Total() => 0;"), "{read}");
    let list = stdout(&codeglance(&repo, grammars.path(), &["grammar", "list"]));
    assert!(
        list.contains(&format!("installed at {}", installed.display())),
        "{list}"
    );

    let mut bytes = fs::read(&installed).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    fs::write(&installed, &bytes).unwrap();
    let refused = stdout(&codeglance(&repo, grammars.path(), &["file", "Cart.cs"]));
    assert!(
        refused.starts_with("6 lines\nC# was refused ("),
        "{refused}"
    );
    assert!(refused.contains("SHA-256"), "{refused}");

    let remove = codeglance(&repo, grammars.path(), &["grammar", "remove", "csharp"]);
    assert_eq!(
        stdout(&remove),
        format!("C# removed: {}\n", installed.display())
    );
    assert!(!installed.exists());
}
