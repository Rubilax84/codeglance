//! A project map that fits a budget: the files and definitions other files
//! name most come first, and what did not fit is counted.

mod support;

use serde_json::json;
use std::process::Command;
use support::TempRepo;
use support::mcp_client::Client;

/// `core.ts` is named by three files, `mid.ts` by one, `leaf.ts` by none;
/// in `core.ts`, `hub` is named by three and `edge` by one.
fn repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(
        "src/core.ts",
        "export function edge() {}\nexport function hub() {}\nfunction own() {}\n",
    )
    .write(
        "src/mid.ts",
        "import { hub, edge } from './core';\nexport function mid() { hub(); edge(); }\n",
    )
    .write(
        "src/leaf.ts",
        "import { hub, mid } from './x';\nexport function leaf() { hub(); mid(); }\n",
    )
    .write("src/other.ts", "hub();\n")
    .commit();
    repo
}

#[test]
fn the_most_named_files_and_definitions_come_first_and_the_rest_is_counted() {
    let repo = repo();
    let (tools, _) = repo.tools();
    let whole = tools.map_project("src", Some(10_000)).unwrap();
    assert_eq!(
        whole,
        "dir src  4 files\n\
         core.ts  3  named in 3  function hub L2-2; function edge L1-1\n\
         mid.ts  2  named in 1  function mid L2-2\n\
         leaf.ts  2  function leaf L2-2\n\
         other.ts  1\n\
         Most named first (by name, approximate)."
    );
    let only_header = tools.map_project("src", Some(1)).unwrap();
    assert_eq!(
        only_header,
        "dir src  4 files\n\
         Most named first (by name, approximate); left out for 1 tokens: 4 files, 4 definitions."
    );
    let unbudgeted = tools.map_project("src", None).unwrap();
    assert!(
        unbudgeted.starts_with("dir src  4 files\ncore.ts"),
        "{unbudgeted}"
    );
    assert!(!unbudgeted.contains("Most named"), "{unbudgeted}");
}

/// Every budget from the least to one that holds it all: the map fits,
/// core.ts comes first and with `hub` before `edge`, and what is shown
/// and what is counted add up to the whole.
#[test]
fn every_budget_is_kept_and_what_is_left_out_is_what_is_not_shown() {
    let repo = repo();
    let (tools, _) = repo.tools();
    let mut first_symbol = None;
    let mut all_files_some_cut = false;
    for budget in 40..=80 {
        let map = tools.map_project("src", Some(budget)).unwrap();
        assert!(
            map.len() <= budget * 4,
            "{budget}: {} bytes\n{map}",
            map.len()
        );
        let lines: Vec<&str> = map.lines().collect();
        let files = &lines[1..lines.len() - 1];
        if let Some(core) = files.first() {
            assert!(core.starts_with("core.ts  3  named in 3"), "{map}");
            if core.contains("function") {
                first_symbol.get_or_insert(core.to_string());
            }
        }
        let shown = files.iter().map(|f| f.matches(" L").count()).sum::<usize>();
        let footer = lines[lines.len() - 1];
        let left = match footer.split_once(": ") {
            None => (0, 0),
            Some((_, counts)) => {
                let numbers: Vec<usize> = counts
                    .split(|c: char| !c.is_ascii_digit())
                    .filter_map(|n| n.parse().ok())
                    .collect();
                match numbers[..] {
                    [files, symbols] => (files, symbols),
                    [symbols] => (0, symbols),
                    _ => panic!("{footer}"),
                }
            }
        };
        assert_eq!(
            (files.len() + left.0, shown + left.1),
            (4, 4),
            "{budget}\n{map}"
        );
        if left == (0, 0) {
            assert!(footer.ends_with("approximate)."), "{footer}");
        } else if left.0 == 0 {
            assert!(
                footer.ends_with(&format!("tokens: {} definitions.", left.1)),
                "{footer}"
            );
            all_files_some_cut = true;
        }
    }
    assert!(
        all_files_some_cut,
        "a budget shows every file, not every definition"
    );
    assert_eq!(
        first_symbol.as_deref(),
        Some("core.ts  3  named in 3  function hub L2-2")
    );
}

#[test]
fn budget_is_an_option_of_the_command_and_of_map_project() {
    let repo = repo();
    let command = |budget: &str| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(["map", "src", "--budget", budget])
            .current_dir(repo.root())
            .output()
            .unwrap()
    };
    let out = command("50");
    assert!(out.status.success());
    let printed = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        printed.starts_with("dir src  4 files\ncore.ts"),
        "{printed}"
    );
    assert!(!command("0").status.success());
    let mut client = Client::start(&repo);
    client.initialize();
    let (failed, text) = client.call(
        2,
        "map_project",
        json!({"target": "src", "budget_tokens": 50}),
    );
    assert!(!failed, "{text}");
    assert_eq!(text, printed.trim_end());
    client.finish();
}

/// A name in more files than a tenth of the code, and more than
/// `COMMON_FLOOR`, is another symbol's as often as not: it ranks nothing.
#[test]
fn a_name_too_common_ranks_nothing() {
    use codeglance::ranked::COMMON_FLOOR;
    let repo = TempRepo::new();
    repo.write(
        "a.ts",
        "export function read() {}\nexport function rare() {}\n",
    )
    .write("b.ts", "export function mid() {}\n")
    .write("c.ts", "mid(); rare();\n")
    .write("d.ts", "mid();\n");
    for n in 0..=COMMON_FLOOR {
        repo.write(&format!("r{n:02}.ts"), "read();\n");
    }
    repo.commit();
    let (tools, _) = repo.tools();
    let map = tools.map_project(".", Some(10_000)).unwrap();
    let lines: Vec<&str> = map.lines().collect();
    assert_eq!(lines[1], "b.ts  1  named in 2  function mid L1-1", "{map}");
    assert_eq!(
        lines[2], "a.ts  2  named in 1  function rare L2-2; function read L1-1",
        "{map}"
    );
}

/// In a larger code base the line is a tenth of its files: a name in 25 of
/// 250 is not too common yet.
#[test]
fn in_a_larger_code_base_a_name_is_common_past_a_tenth_of_it() {
    use codeglance::ranked::COMMON_SHARE;
    let repo = TempRepo::new();
    repo.write("a.ts", "export function wide() {}\n");
    let files = 250;
    let naming = files / COMMON_SHARE;
    for n in 1..files {
        let text = if n <= naming {
            "wide();\n"
        } else {
            "other();\n"
        };
        repo.write(&format!("f{n:03}.ts"), text);
    }
    repo.commit();
    let (tools, _) = repo.tools();
    let map = tools.map_project(".", Some(10_000)).unwrap();
    assert_eq!(
        map.lines().nth(1),
        Some(format!("a.ts  1  named in {naming}  function wide L1-1").as_str()),
        "{map}"
    );
}

#[test]
fn incremental_map_matches_cold_maps_after_exports_edits_moves_and_deletes() {
    let repo = TempRepo::new();
    repo.write("src/app/index.ts", "export function run(){ ship(); }\n")
        .write("src/store/api.ts", "export function save(){}\n")
        .commit();
    let (tools, _) = repo.tools();
    let check = |target: &str| {
        let warm = tools.project_view(target, None, true).unwrap();
        let cold = repo.tools().0.project_view(target, None, true).unwrap();
        assert_eq!(warm, cold);
        warm
    };
    assert!(!check("src").contains(" -> src/store"));
    repo.write("src/store/api.ts", "export function ship(){}\n");
    assert!(check("src").contains(" -> src/store"));
    check("src/store");
    assert!(check("src").contains(" -> src/store"));
    repo.write("src/app/index.ts", "export function run(){ save(); }\n");
    assert!(!check("src").contains(" -> src/store"));
    repo.write("src/backup/new.ts", "export function save(){}\n");
    assert!(check("src").contains(" -> src/backup"));
    std::fs::rename(
        repo.root().join("src/backup/new.ts"),
        repo.root().join("src/store/new.ts"),
    )
    .unwrap();
    assert!(check("src").contains(" -> src/store"));
    std::fs::remove_file(repo.root().join("src/store/new.ts")).unwrap();
    assert!(!check("src").contains(" -> src/store"));
}
