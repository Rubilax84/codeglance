//! `dead` lists the top-level definitions no other file names and their
//! own file only declares, and leaves out what is wired from outside the
//! code: tests, entry files, members, decorated and attributed ones.

mod support;

use serde_json::json;
use std::process::Command;
use support::TempRepo;
use support::mcp_client::Client;

fn repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(
        "src/shop.ts",
        "export function used() {}\n\
         export function lonely() {}\n\
         function helper() {}\n\
         export function caller() { helper(); }\n\
         export function overload(a: string): void;\n\
         export function overload(a: any) {}\n\
         @Component({})\n\
         export class Widget {\n  unusedMember() {}\n}\n",
    )
    .write("src/use.ts", "import { used } from './shop';\nused();\n")
    .write("src/index.ts", "export function entry() {}\n")
    .write("src/shop.spec.ts", "export function fixture() {}\n")
    .write(
        "src/lib/core.rs",
        "#[derive(Debug)]\npub struct Plain;\n\
         #[no_mangle]\npub extern \"C\" fn exported() {}\n\
         pub fn main() {}\n\
         pub struct Held;\n\
         impl Drop for Held {\n    fn drop(&mut self) {}\n}\n\
         #[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n",
    )
    .write("src/lib/other.rs", "// lonely is named in a comment here\n")
    .write("docs/a.md", "# used nowhere\n")
    .commit();
    repo
}

#[test]
fn what_no_other_file_names_is_listed_and_what_is_wired_is_not() {
    let repo = repo();
    let (tools, _) = repo.tools();
    let text = tools.dead_code(None).unwrap();
    assert!(
        text.starts_with(
            "src/lib/core.rs\n  1-2  struct  Plain\n\
             src/shop.ts\n  4-4  function  caller\n  5-6  function  overload\n\
             3 definitions in 2 files. No other file names these"
        ),
        "{text}"
    );
    for kept in [
        "used",
        "lonely",
        "helper",
        "Widget",
        "unusedMember",
        "entry",
        "fixture",
        "exported",
        "main",
        "drop",
        "tests",
        "Held",
    ] {
        assert!(!text.contains(&format!("  {kept}\n")), "{kept}: {text}");
    }
    assert!(text.contains("approximate"), "{text}");
    assert_eq!(
        tools.dead_code(Some("src/lib")).unwrap().lines().next(),
        Some("src/lib/core.rs")
    );
    assert!(
        tools
            .dead_code(Some("src/lib/other.rs"))
            .unwrap()
            .starts_with("Nothing found unused.")
    );
}

#[test]
fn past_the_most_listed_the_rest_is_counted() {
    let repo = TempRepo::new();
    let many: String = (0..codeglance::dead::DEAD_SHOWN + 2)
        .map(|n| format!("export function f{n:03}() {{}}\n"))
        .collect();
    repo.write("a.ts", &many).commit();
    let (tools, _) = repo.tools();
    let text = tools.dead_code(None).unwrap();
    assert!(
        text.contains("\n… 2 more\n202 definitions in 1 files."),
        "{text}"
    );
}

#[test]
fn dead_is_a_command_and_a_deferred_tool() {
    let repo = repo();
    let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["dead", "src"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(out.status.success());
    let printed = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(printed.starts_with("src/lib/core.rs\n"), "{printed}");
    let mut client = Client::start(&repo);
    client.initialize();
    let (failed, text) = client.call(2, "dead_code", json!({"target": "src"}));
    assert!(!failed, "{text}");
    assert_eq!(text, printed.trim_end());
    let (failed, said) = client.call(3, "dead_code", json!({"target": "no/such"}));
    assert!(failed, "{said}");
    client.finish();
}
