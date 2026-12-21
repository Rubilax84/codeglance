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
    let (failed, plan) = client.call(
        4,
        "review_diff",
        json!({"ref": "HEAD", "impact": true, "depth": 3}),
    );
    assert!(!failed, "{plan}");
    assert_eq!(plan, impact(&repo, &["--depth", "3"]).trim_end());
    client.finish();
}

fn impact(repo: &TempRepo, options: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["review", "--diff", "HEAD", "--impact"])
        .args(options)
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn impact_explains_each_hop_and_excludes_a_same_named_caller_in_another_module() {
    let repo = chain();
    repo.write(
        "src/other.spec.ts",
        "import { mid } from './unrelated';\nit('other', () => mid());\n",
    );
    let text = impact(&repo, &["--depth", "3"]);
    assert!(text.contains("Suggested test files (3)"), "{text}");
    assert!(
        text.contains(
            "src/core.ts:1 core -> src/mid.ts:2 mid -> src/top.ts:2 top -> src/top.spec.ts:2"
        ),
        "{text}"
    );
    assert!(!text.contains("other.spec.ts"), "{text}");
    assert!(text.contains("1 name-only"), "{text}");
    assert!(text.find("core.spec.ts").unwrap() < text.find("mid.spec.ts").unwrap());
    assert!(text.find("mid.spec.ts").unwrap() < text.find("top.spec.ts").unwrap());
    let compact = impact(&repo, &["--compact"]);
    assert!(compact.contains("Suggested test files (2)"), "{compact}");
    assert!(!compact.contains(" -> ") && !compact.contains("top.spec.ts"));
    let direct = impact(&repo, &["--depth", "1"]);
    assert!(direct.contains("Suggested test files (1)"), "{direct}");
}

#[test]
fn impact_merges_shared_routes_and_keeps_the_shortest_path_through_a_cycle() {
    let repo = TempRepo::new();
    repo.write("src/a.ts", "export function left() { return 1; }\nexport function right() { return 2; }\n")
        .write("src/b.ts","import {left, right} from './a';\nexport function middle() { return left() + right() + end(); }\nexport function end() { return middle(); }\n")
        .write("src/z.spec.ts","import {middle,end} from './b';\nit('both', () => middle() + end());\n")
        .write("src/a.spec.ts","import {left} from './a';\nit('left', () => left());\n")
        .write("src/y.spec.ts","import {left,right} from './a';\nit('both', () => left() + right());\n")
        .commit();
    repo.write(
        "src/a.ts",
        "export function left() { return 3; }\nexport function right() { return 4; }\n",
    );
    let text = impact(&repo, &["--depth", "3"]);
    assert!(
        text.contains("src/z.spec.ts  distance 2  changed 2"),
        "{text}"
    );
    assert_eq!(
        text.matches("middle -> src/z.spec.ts:2").count(),
        2,
        "{text}"
    );
    assert!(!text.contains("end ->"), "{text}");
    assert!(
        text.find("y.spec.ts").unwrap() < text.find("a.spec.ts").unwrap(),
        "{text}"
    );
    assert!(
        text.find("a.spec.ts").unwrap() < text.find("z.spec.ts").unwrap(),
        "{text}"
    );
}

#[test]
fn impact_does_not_cross_an_unverified_edge_or_count_a_renamed_import_as_a_call() {
    let repo = chain();
    repo.write(
        "src/external.ts",
        "export function unknown() { return core(); }\n",
    )
    .write(
        "src/external.spec.ts",
        "import {unknown} from './external';\nit('different', () => unknown());\n",
    )
    .write(
        "src/alias.spec.ts",
        "import {core as renamed} from './core';\nit('alias', () => renamed());\n",
    );
    repo.commit();
    repo.write("src/core.ts", "export function core() {\n  return 3;\n}\n");
    let text = impact(&repo, &[]);
    assert!(!text.contains("external.spec.ts"), "{text}");
    assert!(!text.contains("alias.spec.ts"), "{text}");
    assert!(text.contains("1 renamed imports"), "{text}");
}

#[test]
fn impact_skips_local_bindings_but_keeps_calls_in_a_different_function() {
    let repo = TempRepo::new();
    repo.write("src/main.rs", "fn main() { start(); }\n")
        .write("src/member.rs", "use crate::tools;\n#[test]\nfn unrelated() { tools::new().main(); }\n")
        .write("src/other.rs", "use crate::tools;\n#[test]\nfn local() {\n    let main = tools::new();\n    check(main);\n}\n#[test]\nfn real() {\n    crate::main();\n}\n")
        .commit();
    repo.write("src/main.rs", "fn main() { restart(); }\n");
    let text = impact(&repo, &[]);
    assert!(!text.contains("member.rs"), "{text}");
    assert!(text.contains("main -> src/other.rs:9"), "{text}");
}

#[test]
fn impact_names_gaps_and_limits_the_caller_frontier() {
    let repo = TempRepo::new();
    let functions: String = (0..CHAIN_NAMES_MAX + 2)
        .map(|n| format!("export function caller{n}() {{ return changed(); }}\n"))
        .collect();
    repo.write("src/source.ts", "export function changed() { return 1; }\n")
        .write(
            "src/many.ts",
            &format!("import {{changed}} from './source';\n{functions}"),
        )
        .commit();
    repo.write("src/source.ts", "export function changed() { return 2; }\n");
    let text = impact(&repo, &["--compact"]);
    assert!(
        text.contains("2 unresolved or capped caller sites"),
        "{text}"
    );
    assert!(
        text.contains("without a suggested test (1)\n  src/source.ts:1 changed"),
        "{text}"
    );
}
