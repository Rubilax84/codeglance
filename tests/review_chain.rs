//! The review follows the callers of each changed definition a few levels
//! up by name, and lists the tests reached through them, the closest
//! first; a name too common, or past the most a level looks up, is not
//! followed, and the map says it is name-based.

mod support;

use codeglance::outline::Outliners;
use codeglance::regions::{CodeRegions, MemoryRegions};
use codeglance::repo::SingleRoot;
use codeglance::review::{CHAIN_HITS_MAX, CHAIN_NAMES_MAX, Reach, Review};
use serde_json::json;
use std::process::Command;
use support::mcp_client::Client;
use support::{TempRepo, counting_outlines};

fn review(repo: &TempRepo) -> Review {
    let parses = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    Review::new(
        Box::new(SingleRoot::new(repo.root().to_path_buf())),
        counting_outlines(&parses),
        CodeRegions::new(Box::<MemoryRegions>::default(), Outliners::code()),
    )
}

/// `core` changed; `mid` calls it, `top` calls `mid`, `main` calls `top`;
/// `boot` calls `main`; a test names each of the first three.
fn chain() -> TempRepo {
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
            "import { top } from './top';\nit('top', () => top());\n\
             export function topTwice() {\n  top();\n  return top();\n}\n",
        )
        .commit();
    repo.write("src/core.ts", "export function core() {\n  return 2;\n}\n");
    repo
}

fn tests_of(reach: &Reach) -> Vec<String> {
    reach
        .tests
        .iter()
        .map(|t| format!("{}:{} {}", t.place.path, t.place.line, t.level))
        .collect()
}

#[test]
fn callers_of_callers_are_followed_to_the_depth_asked_and_their_tests_listed_closest_first() {
    let repo = chain();
    let review = review(&repo);
    let one = &review.reaches("HEAD", 1).unwrap()[0];
    assert!(one.callers.is_empty() && !one.beyond_direct(), "{one:?}");
    assert_eq!(tests_of(one), ["src/core.spec.ts:2 1"]);
    let two = &review.reaches("HEAD", 2).unwrap()[0];
    assert_eq!(two.callers, [(2, "top".to_owned())]);
    assert_eq!(
        tests_of(two),
        ["src/core.spec.ts:2 1", "src/mid.spec.ts:2 2"]
    );
    let three = &review.reaches("HEAD", 3).unwrap()[0];
    assert_eq!(
        three.callers,
        [(2, "top".to_owned()), (3, "main".to_owned())]
    );
    assert_eq!(
        tests_of(three),
        [
            "src/core.spec.ts:2 1",
            "src/mid.spec.ts:2 2",
            "src/top.spec.ts:2 3",
            "src/top.spec.ts:4 3"
        ],
        "topTwice names top on two lines and is one test"
    );
    assert_eq!(
        review.reaches("HEAD", 9).unwrap(),
        review.reaches("HEAD", 3).unwrap(),
        "at most three levels"
    );
    let text = review.review_at("HEAD", 3).unwrap();
    assert!(
        text.contains("\n    callers  2 up: top; 3 up: main\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "\n    tests reached  4, closest first: src/core.spec.ts:2 (names it), \
             src/mid.spec.ts:2 (2 up), src/top.spec.ts:2 (3 up), src/top.spec.ts:4 topTwice (3 up)\n"
        ),
        "{text}"
    );
    assert!(text.contains("followed by name"), "{text}");
    let direct = review.review_at("HEAD", 1).unwrap();
    assert!(
        !direct.contains("callers") && !direct.contains("followed by name"),
        "{direct}"
    );
    assert_eq!(
        review.review("HEAD").unwrap(),
        review.review_at("HEAD", 2).unwrap()
    );
}

#[test]
fn a_cycle_ends_and_a_declaration_or_an_import_is_no_call() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function core() {\n  return 1;\n}\n")
        .write(
            "b.ts",
            "import { core } from './a';\nimport { pong } from './c';\nexport function ping() {\n  core();\n  return pong();\n}\n",
        )
        .write(
            "c.ts",
            "import { ping } from './b';\nexport function pong() {\n  return ping();\n}\n",
        )
        .commit();
    repo.write("a.ts", "export function core() {\n  return 2;\n}\n");
    let reach = &review(&repo).reaches("HEAD", 3).unwrap()[0];
    assert_eq!(
        reach.callers,
        [(2, "pong".to_owned())],
        "ping is not again a caller"
    );
    assert_eq!(reach.cut, 0);
    let text = review(&repo).review_at("HEAD", 3).unwrap();
    assert!(text.contains("\n    callers  2 up: pong\n"), "{text}");
    assert!(
        !text.contains("    tests reached"),
        "no test reaches it: {text}"
    );
    // A method calls it; another file declares a function of the method's
    // name, and binds a local of it: neither is a call of the method.
    repo.write(
        "d.ts",
        "import { core } from './a';\nexport class Shop {\n  open() {\n    return core();\n  }\n}\n",
    )
    .write(
        "e.ts",
        "export function open() {\n  return 0;\n}\nexport function door() {\n  const open = 1;\n  return 0;\n}\n",
    )
    .write("f.ts", "export function visit(shop) {\n  return shop.open();\n}\n");
    let reach = &review(&repo).reaches("HEAD", 2).unwrap()[0];
    let callers: Vec<&str> = reach.callers.iter().map(|(_, c)| c.as_str()).collect();
    assert!(callers.contains(&"visit"), "{callers:?}");
    assert!(!callers.contains(&"open"), "its declaration: {callers:?}");
    assert!(
        !callers.contains(&"door"),
        "a local of the name: {callers:?}"
    );
}

#[test]
fn a_name_too_common_or_past_the_most_a_level_takes_is_counted_not_followed() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function core() {\n  return 1;\n}\n");
    repo.write(
        "b.ts",
        "import { core } from './a';\nexport function run() {\n  return core();\n}\n",
    );
    let many: String = (0..=CHAIN_HITS_MAX)
        .map(|n| format!("run({n});\n"))
        .collect();
    repo.write("c.ts", &format!("export function loud() {{\n{many}}}\n"))
        .commit();
    repo.write("a.ts", "export function core() {\n  return 2;\n}\n");
    let common = review(&repo);
    let reach = &common.reaches("HEAD", 2).unwrap()[0];
    assert_eq!((reach.callers.len(), reach.cut), (0, 1), "{reach:?}");
    let text = common.review_at("HEAD", 2).unwrap();
    assert!(
        text.contains("\n    callers  1 not followed (too common or too many)\n"),
        "{text}"
    );

    let repo = TempRepo::new();
    repo.write("a.ts", "export function core() {\n  return 1;\n}\n");
    let callers: String = (0..CHAIN_NAMES_MAX + 3)
        .map(|n| format!("export function f{n:03}() {{\n  return core();\n}}\n"))
        .collect();
    repo.write("b.ts", &format!("import {{ core }} from './a';\n{callers}"))
        .commit();
    repo.write("a.ts", "export function core() {\n  return 2;\n}\n");
    let reach = &review(&repo).reaches("HEAD", 2).unwrap()[0];
    assert_eq!(reach.cut, 3, "{reach:?}");
}

#[test]
fn past_the_most_listed_callers_and_tests_are_counted() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function core() {\n  return 1;\n}\n")
        .write(
            "b.ts",
            "import { core } from './a';\nexport function mid() {\n  return core();\n}\n",
        );
    for n in 0..10 {
        repo.write(
            &format!("c{n}.ts"),
            &format!(
                "import {{ mid }} from './b';\nexport function up{n}() {{\n  return mid();\n}}\n"
            ),
        )
        .write(
            &format!("t{n}.spec.ts"),
            "import { mid } from './b';\nit('m', () => mid());\n",
        );
    }
    repo.commit();
    repo.write("a.ts", "export function core() {\n  return 2;\n}\n");
    let text = review(&repo).review("HEAD").unwrap();
    assert!(
        text.contains("2 up: up0, up1, up2, up3, up4, up5, up6, up7; … 2 more\n"),
        "{text}"
    );
    assert!(
        text.contains("    tests reached  10, closest first: t0.spec.ts:2 (2 up), "),
        "{text}"
    );
    assert!(text.contains("t7.spec.ts:2 (2 up), … 2 more\n"), "{text}");
}

#[test]
fn depth_is_an_option_of_the_command_and_of_review_diff() {
    let repo = chain();
    let command = |depth: &str| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(["review", "--diff", "HEAD", "--depth", depth])
            .current_dir(repo.root())
            .output()
            .unwrap()
    };
    let three = command("3");
    assert!(three.status.success());
    let printed = String::from_utf8_lossy(&three.stdout).into_owned();
    assert!(printed.contains("3 up: main"), "{printed}");
    for bad in ["0", "4"] {
        assert!(!command(bad).status.success(), "--depth {bad}");
    }
    let mut client = Client::start(&repo);
    client.initialize();
    let (failed, text) = client.call(2, "review_diff", json!({"ref": "HEAD", "depth": 3}));
    assert!(!failed, "{text}");
    assert_eq!(text, printed.trim_end());
    let (_, default) = client.call(3, "review_diff", json!({"ref": "HEAD"}));
    assert!(
        default.contains("2 up: top") && !default.contains("3 up"),
        "{default}"
    );
    client.finish();
}
