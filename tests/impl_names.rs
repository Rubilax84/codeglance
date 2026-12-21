//! A Rust `impl` block is named `Trait for Type`: one name with spaces.
//! Each CLI argument and each element of `names` is one name whole, so it
//! is read, found and its uses listed as one lookup; only a string is
//! split at spaces and commas.

mod support;

use serde_json::json;
use std::process::{Command, Output};
use support::TempRepo;
use support::mcp_client::Client;

const IMPL_NAME: &str = "Embedder for CoreMl";
const SOURCE: &str = "pub trait Embedder {\n    fn embed(&self);\n}\n\npub struct CoreMl;\n\n\
impl Embedder for CoreMl {\n    fn embed(&self) {}\n}\n\npub fn run(model: &CoreMl) {\n    model.embed();\n}\n";

fn repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("src/lib.rs", SOURCE).commit();
    repo
}

fn codeglance(repo: &TempRepo, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .current_dir(repo.root())
        .output()
        .unwrap()
}

fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The answer to `IMPL_NAME` alone: the impl block, and not three lookups
/// (`Embedder`, `for`, `CoreMl`).
fn is_the_impl_alone(answer: &str) {
    assert!(answer.contains(IMPL_NAME), "{answer}");
    assert!(!answer.contains("`for`"), "looked up `for`: {answer}");
    assert!(
        !answer.contains("struct  CoreMl"),
        "looked up `CoreMl`: {answer}"
    );
}

#[test]
fn one_cli_argument_with_spaces_is_one_name_for_read_find_and_uses() {
    let repo = repo();
    for command in ["read", "find", "uses"] {
        let out = codeglance(&repo, &[command, IMPL_NAME]);
        assert!(out.status.success(), "{command}: {}", text(&out));
        is_the_impl_alone(&text(&out));
    }
}

#[test]
fn separate_cli_arguments_are_still_separate_names() {
    let repo = repo();
    let out = codeglance(&repo, &["find", "CoreMl", "run"]);
    let answer = text(&out);
    assert!(out.status.success(), "{answer}");
    assert!(
        answer.contains("struct  CoreMl") && answer.contains("function  run"),
        "{answer}"
    );
    let plain = text(&codeglance(&repo, &["read", "run"]));
    assert!(plain.contains("pub fn run"), "{plain}");
}

#[test]
fn a_names_element_with_spaces_is_one_name_for_each_lookup_tool() {
    let repo = repo();
    let mut client = Client::start(&repo);
    client.initialize();
    // Compare the argument forms with independent read histories.
    let mut other = Client::start(&repo);
    other.initialize();
    for (id, tool) in [(2, "read_symbol"), (3, "find_symbol"), (4, "find_uses")] {
        let (failed, answer) = client.call(id, tool, json!({"names": [IMPL_NAME]}));
        assert!(!failed, "{tool}: {answer}");
        is_the_impl_alone(&answer);
        let (failed, listed) = other.call(id + 10, tool, json!({"name": [IMPL_NAME]}));
        assert!(
            !failed && listed == answer,
            "{tool}, a `name` list: {listed}"
        );
    }
    other.finish();
    let (failed, two) = client.call(5, "find_symbol", json!({"names": [IMPL_NAME, "run"]}));
    assert!(!failed, "{two}");
    assert!(
        two.contains(IMPL_NAME) && two.contains("function  run") && !two.contains("`for`"),
        "{two}"
    );
    client.finish();
}
