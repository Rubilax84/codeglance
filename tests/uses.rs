//! `codeglance uses` and find_uses: who uses a definition asked of any
//! name, by the pass a review makes; and the exit status of `find`,
//! `read` and `uses` for a script: 0 an answer, 3 an ambiguous name, 4
//! nothing found, the worst of several names.

mod support;

use codeglance::outline::Outliners;
use codeglance::review::{CHAIN_DEPTH_MAX, DEFINITIONS_MAX, FILES_SHOWN, Review};
use codeglance::several::Status;
use serde_json::json;
use std::process::{Command, Output};
use support::mcp_client::Client;
use support::review::review_with;
use support::{CacheGone, TempRepo};

fn review(repo: &TempRepo) -> Review {
    review_with(repo, Outliners::code)
}

/// `core` called by `mid`, called by `top`, called by `main`, called by
/// `boot`; a test names each of the first three. `dup` is defined in two
/// files, `Cart` and `Shop` both have an `add`, and `Order` is a Rust
/// struct with two `impl` blocks.
fn fixture() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("src/core.ts", "export function core() {\n  return 1;\n}\n")
        .write(
            "src/mid.ts",
            "import { core } from './core';\nexport function mid() {\n  return core();\n}\n",
        )
        .write(
            "src/top.ts",
            "import { mid } from './mid';\nexport function top() {\n  return mid();\n}\n",
        )
        .write(
            "src/main.ts",
            "import { top } from './top';\nexport function main() {\n  return top();\n}\n",
        )
        .write(
            "src/boot.ts",
            "import { main } from './main';\nexport function boot() {\n  return main();\n}\n",
        )
        .write(
            "src/core.spec.ts",
            "import { core } from './core';\nit('core', () => core());\n",
        )
        .write(
            "src/mid.spec.ts",
            "import { mid } from './mid';\nit('mid', () => mid());\n",
        )
        .write(
            "src/top.spec.ts",
            "import { top } from './top';\nit('top', () => top());\n",
        )
        .write("src/extra.ts", "export function core2() {\n  return 2;\n}\n")
        .write("src/one.ts", "export function dup() {\n  return 1;\n}\n")
        .write("src/two.ts", "export function dup() {\n  return 2;\n}\n")
        .write(
            "src/cart.ts",
            "export class Cart {\n  add() {\n    return 1;\n  }\n}\n",
        )
        .write(
            "src/shop.ts",
            "export class Shop {\n  add() {\n    return 2;\n  }\n}\n",
        )
        .write(
            "src/order.rs",
            "pub struct Order;\nimpl Order {\n    pub fn total(&self) {}\n}\nimpl Drop for Order {\n    fn drop(&mut self) {}\n}\n",
        )
        .commit();
    repo
}

fn uses(repo: &TempRepo, names: &str, depth: usize) -> (Status, String) {
    let answered = review(repo).uses_of(names, depth).unwrap();
    (answered.status, answered.text)
}

#[test]
fn a_definition_shows_its_uses_and_the_tests_that_name_it_by_its_direct_uses_first() {
    let repo = fixture();
    let (status, text) = uses(&repo, "core", 1);
    assert_eq!(status, Status::Answered);
    assert!(
        text.starts_with("src/core.ts\n  1-3  function  core\n    used   1: src/mid.ts:3 mid\n"),
        "{text}"
    );
    assert!(
        text.contains("\n    tests  1: src/core.spec.ts:2\n"),
        "{text}"
    );
    assert!(
        !text.contains("callers") && !text.contains("followed by name"),
        "one level is the direct uses only: {text}"
    );
}

#[test]
fn the_answer_says_a_name_is_found_by_name_and_a_common_one_gathers_other_calls() {
    let repo = fixture();
    for name in ["core", "dup", "Order"] {
        let (_, text) = uses(&repo, name, 1);
        assert!(
            text.contains("found by name and not by type: a common name"),
            "{name}: {text}"
        );
    }
}

#[test]
fn callers_are_followed_to_the_depth_asked_with_the_tests_reached_through_them() {
    let repo = fixture();
    let (_, two) = uses(&repo, "core", 2);
    assert!(two.contains("\n    callers  2 up: top\n"), "{two}");
    assert!(two.contains("tests reached  2, closest first"), "{two}");
    assert!(two.contains("src/mid.spec.ts:2 (2 up)"), "{two}");
    assert!(!two.contains("3 up"), "{two}");
    let (_, three) = uses(&repo, "core", 3);
    assert!(three.contains("callers  2 up: top; 3 up: main"), "{three}");
    assert!(three.contains("src/top.spec.ts:2 (3 up)"), "{three}");
    assert!(three.contains("followed by name"), "{three}");
    assert!(
        !three.contains("levels, the most"),
        "three is not past the cap: {three}"
    );
}

#[test]
fn a_depth_past_the_most_is_five_levels_and_says_so() {
    let repo = fixture();
    let (_, three) = uses(&repo, "core", CHAIN_DEPTH_MAX);
    let (_, nine) = uses(&repo, "core", 9);
    assert_eq!(
        nine.replace("callers followed 5 levels, the most\n", ""),
        three
    );
    assert!(
        nine.contains("callers followed 5 levels, the most"),
        "{nine}"
    );
    let (_, zero) = uses(&repo, "core", 0);
    assert_eq!(zero, uses(&repo, "core", 1).1, "none is the direct uses");
}

#[test]
fn a_name_with_no_definition_is_missing_and_lists_the_names_that_start_with_it() {
    let repo = fixture();
    let (status, text) = uses(&repo, "nothing", 1);
    assert_eq!(status, Status::Missing);
    assert_eq!(text, "no definition of `nothing`");
    let (status, text) = uses(&repo, "cor", 1);
    assert_eq!(status, Status::Missing);
    assert!(
        text.starts_with("no definition named exactly `cor`; these start with `cor`:\n"),
        "{text}"
    );
    assert!(text.contains("src/core.ts:1"), "{text}");
}

#[test]
fn a_name_with_two_definitions_is_ambiguous_and_lists_each_with_its_own_uses() {
    let repo = fixture();
    let (status, text) = uses(&repo, "dup", 1);
    assert_eq!(status, Status::Ambiguous);
    assert!(
        text.starts_with(
            "2 definitions named `dup`, each with its own uses; `Class.method` takes one\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("src/one.ts\n  1-3  function  dup")
            && text.contains("src/two.ts\n  1-3  function  dup"),
        "{text}"
    );
    let (status, text) = uses(&repo, "Cart.add", 1);
    assert_eq!(status, Status::Answered, "Class.method takes one: {text}");
    assert!(
        text.contains("src/cart.ts") && !text.contains("src/shop.ts"),
        "{text}"
    );
    assert_eq!(uses(&repo, "add", 1).0, Status::Ambiguous);
}

#[test]
fn a_struct_and_its_impl_blocks_are_one_definition_and_two_impls_alone_are_not() {
    let repo = fixture();
    assert_eq!(uses(&repo, "Order", 1).0, Status::Answered);
    assert_eq!(uses(&repo, "total", 1).0, Status::Answered);
}

#[test]
fn a_name_is_one_definition_though_longer_names_start_with_it() {
    let repo = fixture();
    let _gone = CacheGone::of(repo.root());
    let home = tempfile::tempdir().unwrap();
    let out = run(&repo, home.path(), &["find", "core"]);
    assert!(
        stdout(&out).contains("core2"),
        "find lists the longer name too"
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        run(&repo, home.path(), &["find", "cor"]).status.code(),
        Some(4),
        "only longer names start with it"
    );
}

#[test]
fn many_uses_and_many_definitions_are_cut_and_the_rest_counted() {
    let repo = TempRepo::new();
    let callers = FILES_SHOWN + 2;
    repo.write("src/shared.ts", "export function shared() {}\n");
    for n in 0..callers {
        repo.write(
            &format!("src/user{n}.ts"),
            "import { shared } from './shared';\nshared();\n",
        );
    }
    let defined = DEFINITIONS_MAX + 2;
    for n in 0..defined {
        repo.write(&format!("src/def{n}.ts"), "export function many() {}\n");
    }
    repo.commit();
    let (status, text) = uses(&repo, "shared", 1);
    assert_eq!(status, Status::Answered);
    assert!(
        text.contains(&format!("{callers} in {callers} files:")) && text.contains("… 2 more files"),
        "{text}"
    );
    let (status, text) = uses(&repo, "many", 1);
    assert_eq!(status, Status::Ambiguous);
    assert!(text.starts_with("7 definitions named `many`"), "{text}");
    assert_eq!(
        text.matches("\n  1-1  function  many").count(),
        DEFINITIONS_MAX,
        "{text}"
    );
    assert!(
        text.contains("… 2 more of that name, not followed:\n"),
        "{text}"
    );
}

#[test]
fn several_names_answer_each_and_the_status_is_the_worst() {
    let repo = fixture();
    let (status, text) = uses(&repo, "core mid", 1);
    assert_eq!(status, Status::Answered);
    assert!(
        text.contains("function  core") && text.contains("function  mid"),
        "{text}"
    );
    let (status, text) = uses(&repo, "core nothing", 1);
    assert_eq!(status, Status::Missing);
    assert!(text.contains("no definition of `nothing`"), "{text}");
    assert_eq!(uses(&repo, "core dup nothing", 1).0, Status::Ambiguous);
    assert_eq!(uses(&repo, "nothing none", 1).0, Status::Missing);
    assert!(
        review(&repo).uses_of("  ", 1).is_err(),
        "a name is required"
    );
}

fn run(repo: &TempRepo, home: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .current_dir(repo.root())
        .env("HOME", home)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn find_read_and_uses_exit_0_for_an_answer_3_for_an_ambiguous_name_and_4_for_none() {
    let repo = fixture();
    let _gone = CacheGone::of(repo.root());
    let home = tempfile::tempdir().unwrap();
    let code = |args: &[&str]| run(&repo, home.path(), args).status.code();
    for command in ["find", "read", "uses"] {
        assert_eq!(code(&[command, "core"]), Some(0), "{command} core");
        assert_eq!(code(&[command, "dup"]), Some(3), "{command} dup");
        assert_eq!(code(&[command, "nothing"]), Some(4), "{command} nothing");
        if command != "find" {
            assert_eq!(
                code(&[command, "Cart.add"]),
                Some(0),
                "{command} Class.method"
            );
        }
        assert_eq!(
            code(&[command, "core", "mid"]),
            Some(0),
            "{command}: every name answered"
        );
        assert_eq!(
            code(&[command, "core", "nothing"]),
            Some(4),
            "{command}: one of two missing"
        );
        assert_eq!(
            code(&[command, "nothing", "dup"]),
            Some(3),
            "{command}: ambiguous before missing"
        );
        assert_eq!(
            code(&[command, "core", "dup"]),
            Some(3),
            "{command}: one ambiguous"
        );
        assert_eq!(
            code(&[command, "Order"]),
            Some(0),
            "{command}: impls are one"
        );
    }
}

#[test]
fn an_answer_with_a_status_is_printed_whole_and_a_wrong_option_is_still_a_usage_error() {
    let repo = fixture();
    let _gone = CacheGone::of(repo.root());
    let home = tempfile::tempdir().unwrap();
    let out = run(&repo, home.path(), &["uses", "dup"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(stdout(&out).contains("src/one.ts") && stdout(&out).contains("src/two.ts"));
    let out = run(&repo, home.path(), &["find", "dup"]);
    assert!(stdout(&out).contains("src/one.ts:1") && stdout(&out).contains("src/two.ts:1"));
    for depth in ["0", "6"] {
        let out = run(&repo, home.path(), &["uses", "core", "--depth", depth]);
        assert_eq!(out.status.code(), Some(2), "--depth {depth}");
    }
    let out = run(&repo, home.path(), &["uses", "core", "--depth", "3"]);
    assert!(stdout(&out).contains("3 up: main"), "{}", stdout(&out));
    assert_eq!(
        run(&repo, home.path(), &["uses"]).status.code(),
        Some(2),
        "a name is required"
    );
}

#[test]
fn the_exit_codes_are_in_the_help_of_each_command() {
    let repo = fixture();
    let _gone = CacheGone::of(repo.root());
    let home = tempfile::tempdir().unwrap();
    for command in ["find", "read", "uses"] {
        let out = run(&repo, home.path(), &[command, "--help"]);
        let help = stdout(&out);
        for line in [
            "Exit status:",
            "0  every name",
            "3  a name has several",
            "4  a name has none",
        ] {
            assert!(help.contains(line), "{command}: {line}: {help}");
        }
    }
}

#[test]
fn find_uses_answers_what_the_command_prints_and_takes_depth_and_several_names() {
    let repo = fixture();
    let _gone = CacheGone::of(repo.root());
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::start(&repo);
    let instructions = client.initialize();
    assert!(instructions.contains("find_uses"), "{instructions}");
    assert!(instructions.contains("grep in Bash"), "{instructions}");
    let (failed, text) = client.call(2, "find_uses", json!({"name": "core"}));
    assert!(!failed, "{text}");
    let printed = stdout(&run(&repo, home.path(), &["uses", "core"]));
    assert_eq!(text, printed.trim_end());
    let (_, deep) = client.call(3, "find_uses", json!({"name": "core", "depth": 3}));
    assert!(deep.contains("3 up: main"), "{deep}");
    let (_, capped) = client.call(4, "find_uses", json!({"name": "core", "depth": 9}));
    assert!(capped.contains("levels, the most"), "{capped}");
    let (_, several) = client.call(5, "find_uses", json!({"name": ["core", "nothing"]}));
    assert!(
        several.contains("function  core") && several.contains("no definition of `nothing`"),
        "{several}"
    );
    let (failed, said) = client.call(6, "find_uses", json!({"name": "  "}));
    assert!(failed && said.contains("give a name"), "{said}");
    let (failed, listed) = client.call(7, "find_uses", json!({"names": ["core", "nothing"]}));
    assert!(!failed && listed == several, "{listed}");
    let (failed, both) = client.call(8, "find_uses", json!({"names": ["core"], "name": "core"}));
    assert!(failed && both.contains("not both"), "{both}");
    let (failed, empty) = client.call(9, "find_uses", json!({"names": []}));
    assert!(failed && empty.contains("`names` is empty"), "{empty}");
    client.finish();
}

#[test]
fn find_uses_is_deferred_read_only_and_its_schema_is_small() {
    let repo = fixture();
    let mut client = Client::start(&repo);
    client.initialize();
    assert!(!client.always_loaded(2).contains(&"find_uses".to_owned()));
    let list = client.request(3, "tools/list", json!({}));
    let tool = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "find_uses")
        .unwrap()
        .clone();
    let schema = &tool["inputSchema"];
    assert_eq!(schema["properties"]["names"]["type"], "array");
    assert_eq!(schema["properties"]["names"]["items"]["type"], "string");
    assert_eq!(schema["properties"]["name"]["type"], "string");
    assert_eq!(schema["properties"]["depth"]["type"], "integer");
    assert!(schema["properties"]["repo"].is_object());
    assert!(schema.get("required").is_none(), "{schema}");
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    let description = tool["description"].as_str().unwrap();
    assert!(
        description.matches(". ").count() <= 2,
        "short: {description}"
    );
    assert!(description.contains("by name"), "{description}");
    client.finish();
}

#[test]
fn the_instructions_and_the_tool_list_are_byte_identical_across_restarts() {
    // What the server says goes into the prompt's prefix: a byte that
    // differs after a reconnect rewrites the cache behind it (#11).
    let repo = fixture();
    let listing = || {
        let mut client = Client::start(&repo);
        let instructions = client.initialize();
        let list = client.request(2, "tools/list", json!({}));
        client.finish();
        (
            instructions,
            serde_json::to_string(&list["result"]["tools"]).unwrap(),
        )
    };
    let first = listing();
    assert!(first.0.contains("find_symbol"), "{}", first.0);
    assert!(first.1.contains("find_uses"));
    for _ in 0..3 {
        assert_eq!(listing(), first);
    }
}

#[test]
fn find_uses_asks_another_repository_by_repo_and_says_which() {
    let served = TempRepo::new();
    served
        .write("src/served.ts", "export function inServed() {}\n")
        .write(".gitignore", "/other/\n")
        .commit();
    let _gone = CacheGone::of(served.root());
    let other = served.root().join("other");
    std::fs::create_dir_all(other.join("lib")).unwrap();
    std::fs::write(
        other.join("lib/other.ts"),
        "export function inOther() {}\nexport function caller() {\n  inOther();\n}\n",
    )
    .unwrap();
    support::git_in(&other, &["init", "-q", "-b", "main"]);
    support::git_in(&other, &["add", "-A"]);
    support::git_in(&other, &["commit", "-q", "--no-verify", "-m", "fixture"]);
    let other_path = other.to_str().unwrap();
    let mut client = Client::start(&served);
    client.initialize();
    let (failed, text) = client.call(
        2,
        "find_uses",
        json!({"name": "inOther", "repo": other_path}),
    );
    assert!(!failed, "{text}");
    assert_eq!(
        text.lines().next(),
        Some(format!("repo: {other_path}").as_str())
    );
    assert!(
        text.contains("lib/other.ts") && text.contains("caller"),
        "{text}"
    );
    let (_, text) = client.call(3, "find_uses", json!({"name": "inServed"}));
    assert!(
        !text.contains("repo:") && text.contains("src/served.ts"),
        "{text}"
    );
    let (failed, text) = client.call(4, "find_uses", json!({"name": "inOther", "repo": "/"}));
    assert!(failed, "{text}");
    client.finish();
}

#[test]
fn pre_edit_impact_traces_interfaces_subclasses_and_fifth_level_tests_without_a_diff() {
    let repo = TempRepo::new();
    repo.write("api.ts","export interface Storage { save(): void; }\n")
        .write("base.ts","import { Storage } from './api';\nexport class Base implements Storage { save() {} }\n")
        .write("disk.ts","import { Base } from './base';\nexport class Disk extends Base {}\n")
        .write("factory.ts","import { Disk } from './disk';\nexport function makeDisk() { return new Disk(); }\n")
        .write("main.ts","import { makeDisk } from './factory';\nexport function boot() { return makeDisk(); }\n")
        .write("main.test.ts","import { boot } from './main';\nboot();\n")
        .write("unused.ts","// class Unused implements Storage\nconst name = 'extends Base';\n")
        .commit();
    let home = tempfile::tempdir().unwrap();
    let brief = stdout(&run(&repo, home.path(), &["uses", "Storage", "--impact"]));
    assert!(
        brief.contains("depth 3") && !brief.contains("main.test.ts"),
        "{brief}"
    );
    let text = stdout(&run(
        &repo,
        home.path(),
        &["uses", "Storage", "--impact", "--depth", "5"],
    ));
    for expected in [
        "Implemented by  base.ts:2",
        "Extended by  disk.ts:2",
        "main.test.ts  distance 5",
        "api.ts:1 Storage -> base.ts:2 Base -> disk.ts:2 Disk -> factory.ts:2 makeDisk -> main.ts:2 boot -> main.test.ts:2",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert!(!text.contains("unused.ts"), "{text}");
    let mut client = Client::start(&repo);
    client.initialize();
    let (failed, mcp) = client.call(
        3,
        "find_uses",
        json!({"name":"Storage","impact":true,"depth":5}),
    );
    assert!(!failed, "{mcp}");
    assert_eq!(text.trim_end(), mcp.trim_end());
    client.finish();
}

#[test]
fn read_receipts_are_per_symbol_and_work_across_cli_and_mcp() {
    let repo = TempRepo::new();
    repo.write(
        "a.ts",
        "export function first() { return 11; }\nexport function second() { return 22; }\n",
    )
    .commit();
    let home = tempfile::tempdir().unwrap();
    let first = stdout(&run(&repo, home.path(), &["read", "--reuse", "first"]));
    let id = first
        .lines()
        .find_map(|s| s.strip_prefix("Implementation  "))
        .unwrap();
    let mut client = Client::start(&repo);
    client.initialize();
    let read = |client: &mut Client, i| {
        client.call(
            i,
            "read_symbol",
            json!({"names":["first","second"],"seen":[id]}),
        )
    };
    let (failed, answer) = read(&mut client, 3);
    assert!(
        !failed
            && answer.contains("Unchanged")
            && !answer.contains("return 11")
            && answer.contains("return 22"),
        "{answer}"
    );
    repo.write(
        "a.ts",
        "export function first() { return 33; }\nexport function second() { return 22; }\n",
    );
    let (_, answer) = read(&mut client, 4);
    assert!(answer.contains("return 33"), "{answer}");
    client.finish();
}

#[test]
fn impact_follows_a_trait_to_its_local_implementation_and_python_subclasses() {
    let repo = TempRepo::new();
    repo.write("src/lib.rs","pub trait Save {}\npub struct Disk;\nimpl Save for Disk {}\npub fn make() -> Disk { Disk }\n")
        .write("shop.py","class Store:\n    pass\nclass Local(Store):\n    pass\ndef factory():\n    return Local()\n")
        .commit();
    let review = review(&repo);
    for (name, edge, consumer) in [
        (
            "Save",
            "Implemented by  src/lib.rs:3",
            "src/lib.rs:4 make via Disk",
        ),
        (
            "Store",
            "Extended by  shop.py:3",
            "shop.py:6 factory via Local",
        ),
    ] {
        let text = review.impact_of(name, 3, false).unwrap().text;
        assert!(text.contains(edge) && text.contains(consumer), "{text}");
    }
}

/// The answer's `used` and `tests` lines.
fn found_for(repo: &TempRepo, name: &str) -> String {
    let (_, text) = uses(repo, name, 1);
    text.lines()
        .map(str::trim)
        .filter(|line| ["used", "tests"].iter().any(|k| line.starts_with(k)))
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `Cart` is declared in `src/cart/mod.rs`; `total` is in an `impl` of a
/// child module's file.
fn child_impl(extra: &[(&str, &str)]) -> TempRepo {
    let repo = TempRepo::new();
    repo.write("Cargo.toml", "[package]\nname = \"shop\"\n")
        .write("src/lib.rs", "pub mod cart;\npub mod till;\n")
        .write(
            "src/cart/mod.rs",
            "mod sum;\npub struct Cart;\nimpl Cart {\n    pub fn own(&self) {}\n}\npub const MOST: u32 = 9;\n",
        )
        .write(
            "src/cart/sum.rs",
            "use super::Cart;\nimpl Cart {\n    pub fn total(&self) -> u32 {\n        1\n    }\n}\n",
        );
    for (path, text) in extra {
        repo.write(path, text);
    }
    repo.commit();
    repo
}

const TILL: (&str, &str) = (
    "src/till.rs",
    "use crate::cart::Cart;\npub fn pay(cart: &Cart) -> u32 {\n    cart.own();\n    cart.total()\n}\n",
);

#[test]
fn a_method_called_on_a_value_is_found_when_asked_by_name() {
    let repo = child_impl(&[
        TILL,
        (
            "ts/shop.ts",
            "export class Shop {\n  open() {\n    return 1;\n  }\n}\n",
        ),
        (
            "ts/go.ts",
            "import { Shop } from './shop';\nexport function go(s: Shop) {\n  return s.open();\n}\n",
        ),
        ("ts/door.ts", "export function door(d) {\n  d.open();\n}\n"),
    ]);
    let own = found_for(&repo, "Cart.own");
    assert!(own.contains("src/till.rs:3 pay"), "{own}");
    let open = found_for(&repo, "Shop.open");
    assert!(open.contains("ts/go.ts:3 go"), "{open}");
    assert!(!open.contains("door"), "another type's open: {open}");
}

#[test]
fn a_method_in_a_child_module_s_impl_is_used_where_its_type_is_imported() {
    let repo = child_impl(&[
        TILL,
        (
            "tests/pay.rs",
            "use shop::cart::Cart;\n#[test]\nfn pays() {\n    Cart.total();\n    let c = Cart;\n    c.total();\n}\n",
        ),
        ("src/stats.rs", "fn on(x: &Thing) {\n    x.total();\n}\n"),
        (
            "src/named.rs",
            "struct Bill;\nimpl Bill {\n    fn total(&self) {}\n}\nfn on(b: &Bill) {\n    b.total();\n}\n",
        ),
    ]);
    let total = found_for(&repo, "Cart.total");
    let used = total.lines().next().unwrap();
    assert!(used.contains("src/till.rs:4 pay"), "{total}");
    assert!(total.contains("tests/pay.rs:4 pays, 6"), "{total}");
    assert!(
        !total.contains("by name"),
        "all are imports of the type: {total}"
    );
    assert!(!total.contains("stats.rs"), "no Cart there: {total}");
    assert!(!total.contains("named.rs"), "Bill's own total: {total}");
}

#[test]
fn a_value_s_method_in_a_file_that_imports_the_module_but_not_the_type_is_a_name_only() {
    let repo = child_impl(&[(
        "src/held.rs",
        "use crate::cart::MOST;\nfn on(x: &Held) -> u32 {\n    total();\n    Sum::total();\n    x.cart.total() + MOST\n}\n",
    )]);
    let total = found_for(&repo, "Cart.total");
    assert!(
        total.contains("by name") && total.contains("src/held.rs:5 on"),
        "{total}"
    );
    assert!(
        !total.contains(":3") && !total.contains(":4"),
        "bare or through a path: {total}"
    );
}

#[test]
fn an_impl_that_reaches_two_types_of_its_name_confirms_neither() {
    let repo = child_impl(&[
        TILL,
        ("src/zone.rs", "pub struct Cart;\n"),
        (
            "src/cart/sum.rs",
            "use super::Cart;\nuse crate::zone;\nimpl Cart {\n    pub fn total(&self) -> u32 {\n        1\n    }\n}\n",
        ),
    ]);
    let total = found_for(&repo, "Cart.total");
    assert!(
        total.contains("by name") && total.contains("src/till.rs:4 pay"),
        "{total}"
    );
}

#[test]
fn a_class_declared_beside_its_method_is_not_reached_through_another_of_its_name() {
    let repo = TempRepo::new();
    repo.write(
        "base.ts",
        "export class Cart {\n  size() {\n    return 0;\n  }\n}\n",
    )
    .write(
        "cart.ts",
        "import { Cart as Base } from './base';\nexport class Cart extends Base {\n  total() {\n    return 1;\n  }\n}\n",
    )
    .write(
        "pay.ts",
        "import { Cart } from './base';\nexport function pay(c: Cart) {\n  return c.total();\n}\n",
    )
    .commit();
    let total = found_for(&repo, "Cart.total");
    assert!(total.contains("used by name 1: pay.ts:3 pay"), "{total}");
}

#[test]
fn a_type_of_the_same_name_the_impl_does_not_reach_is_not_its_home() {
    let repo = child_impl(&[
        TILL,
        ("src/basket.rs", "pub struct Cart;\n"),
        (
            "src/other.rs",
            "use crate::basket::Cart;\nfn on(c: &Cart) {\n    c.total();\n}\n",
        ),
    ]);
    let total = found_for(&repo, "Cart.total");
    let by_name = total
        .lines()
        .find(|line| line.starts_with("used by name"))
        .unwrap_or("");
    assert!(by_name.contains("src/other.rs:3 on"), "{total}");
    assert!(
        !by_name.contains("till.rs"),
        "till.rs imports its home: {total}"
    );
}

#[test]
fn completeness_and_impact_link_the_tests_of_a_method_in_a_child_module_s_impl() {
    let repo = child_impl(&[(
        "tests/pay.rs",
        "use shop::cart::Cart;\n#[test]\nfn pays() {\n    let c = Cart;\n    c.total();\n}\n",
    )]);
    let (_, before) = {
        let answered = review(&repo).impact_of("Cart.total", 2, false).unwrap();
        (answered.status, answered.text)
    };
    assert!(before.contains("tests/pay.rs"), "{before}");
    repo.write(
        "src/cart/sum.rs",
        "use super::Cart;\nimpl Cart {\n    pub fn total(&self) -> u32 {\n        2\n    }\n}\n",
    );
    let text = review(&repo).completeness("HEAD", 2, false).unwrap().text;
    assert!(
        text.contains("Run test (unchanged)  tests/pay.rs"),
        "{text}"
    );
}
