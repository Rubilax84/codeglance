//! A file with a syntax error (an edit half done, merge conflict markers)
//! outlines only up to where the parser lost its way. Every surface says
//! so instead of answering from the short outline as if it were whole:
//! file and map mark it, find and read name it when nothing was found,
//! the read guard lets a whole read of it run, and the grep guard leaves
//! a grep to run when such a file holds the name.

mod support;

use codeglance::cache::MemoryCache;
use codeglance::find::Asked;
use codeglance::hook::LONG_FILE_LINES;
use codeglance::outline::{Outliners, SymbolKind};
use codeglance::outlines::Outlines;
use codeglance::repo::SingleRoot;
use codeglance::tools::{Exact, Tools};
use serde_json::json;
use support::TempRepo;
use support::hook_run::{hook_at_home, refused};

const PARSE_ERRORS: &str = "parse errors: outline may be incomplete";

/// `ok2` and `After` come after the error: the outline holds `ok1` alone.
const BROKEN_TS: &str = "export function ok1() {}\nexport function broken( {\nexport function ok2() {}\nexport class After { m() {} }\n";
const CONFLICT_TS: &str = "export function a() {}\n<<<<<<< HEAD\nexport function b() {}\n=======\nexport function c() {}\n>>>>>>> other\nexport function d() {}\n";
const BROKEN_PY: &str = "def ok1():\n    pass\n\nVALUE = (\n\ndef ok2():\n    pass\n";
const CLEAN_TS: &str = "export function clean() {}\n";

fn tools(repo: &TempRepo) -> Tools {
    Tools::new(
        Box::new(SingleRoot::new(repo.root().to_path_buf())),
        Outlines::new(Box::<MemoryCache>::default(), Outliners::standard()),
    )
}

fn repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("broken.ts", BROKEN_TS)
        .write("conflict.ts", CONFLICT_TS)
        .write("broken.py", BROKEN_PY)
        .write("clean.ts", CLEAN_TS)
        .commit();
    repo
}

#[test]
fn the_outline_of_a_file_with_parse_errors_says_it_may_be_incomplete() {
    let repo = repo();
    let tools = tools(&repo);
    let broken = tools.map_file("broken.ts").unwrap();
    assert_eq!(
        broken,
        format!("export function ok1 L1-1\n4 lines\n{PARSE_ERRORS}")
    );
    let conflict = tools.map_file("conflict.ts").unwrap();
    assert!(
        conflict.ends_with(&format!("7 lines\n{PARSE_ERRORS}")),
        "{conflict}"
    );
    let python = tools.map_file("broken.py").unwrap();
    assert!(python.ends_with(PARSE_ERRORS), "{python}");
    let clean = tools.map_file("clean.ts").unwrap();
    assert!(!clean.contains("parse errors"), "{clean}");
}

#[test]
fn a_script_block_with_parse_errors_marks_its_component() {
    let repo = TempRepo::new();
    let script =
        |code: &str| format!("<template><p /></template>\n<script lang=\"ts\">\n{code}</script>\n");
    repo.write("Broken.vue", &script(BROKEN_TS))
        .write("Clean.vue", &script(CLEAN_TS))
        .commit();
    let tools = tools(&repo);
    let broken = tools.map_file("Broken.vue").unwrap();
    assert!(broken.ends_with(PARSE_ERRORS), "{broken}");
    let clean = tools.map_file("Clean.vue").unwrap();
    assert!(!clean.contains("parse errors"), "{clean}");
}

#[test]
fn a_map_names_the_files_with_parse_errors_under_it() {
    let repo = repo();
    let map = tools(&repo).map_project(".", None).unwrap();
    assert!(
        map.ends_with(
            "\nparse errors, outlines may be incomplete: broken.py, broken.ts, conflict.ts"
        ),
        "{map}"
    );
    let clean = TempRepo::new();
    clean.write("clean.ts", CLEAN_TS).commit();
    let map = tools(&clean).map_project(".", None).unwrap();
    assert!(!map.contains("parse errors"), "{map}");
}

#[test]
fn find_and_read_name_the_files_with_parse_errors_when_nothing_was_found() {
    let repo = repo();
    let tools = tools(&repo);
    let line = "not read: 3 past a parse error (broken.py, broken.ts, conflict.ts)";
    let missing = tools.find_symbol("After", None).unwrap();
    assert_eq!(missing, format!("no definition of `After`\n{line}"));
    let missing = tools.read_symbol("After", None).unwrap();
    assert!(missing.ends_with(&format!("\n{line}")), "{missing}");
    let found = tools.find_symbol("clean", None).unwrap();
    assert!(!found.contains("not read"), "found: {found}");
    let body = tools.read_symbol("clean", None).unwrap();
    assert!(!body.contains("not read"), "found: {body}");
}

fn asked(name: &str) -> Asked<'_> {
    Asked {
        name,
        kinds: &[SymbolKind::Function, SymbolKind::Class],
        longer: false,
    }
}

#[test]
fn a_grep_runs_when_a_file_with_parse_errors_holds_the_name() {
    let repo = repo();
    repo.write(
        "other.ts",
        "export function ok2() {}\nexport function d2() {}\n",
    )
    .commit();
    let tools = tools(&repo);
    let scanned = repo.scan();
    let everywhere = |_: &str| true;
    let exact = |name| tools.exact_definitions(&scanned, asked(name), None, &everywhere);
    assert_eq!(
        exact("ok2").unwrap(),
        Exact::Unknown,
        "broken.ts holds ok2 past its error"
    );
    assert_eq!(exact("After").unwrap(), Exact::Unknown);
    assert!(
        matches!(exact("d2").unwrap(), Exact::Found { total: 1, .. }),
        "no file with parse errors names d2"
    );
    assert_eq!(exact("nowhere").unwrap(), Exact::Nowhere);
}

/// A file of `LONG_FILE_LINES` and more: `body` and many lines after it.
fn long(body: &str, line: &str) -> String {
    format!("{body}{}", line.repeat(LONG_FILE_LINES + 1))
}

#[test]
fn a_whole_read_of_a_long_file_with_parse_errors_runs() {
    let repo = TempRepo::new();
    let home = tempfile::tempdir().unwrap();
    repo.write("broken.ts", &long(BROKEN_TS, "export const x = 1;\n"))
        .write("conflict.ts", &long(CONFLICT_TS, "export const x = 1;\n"))
        .write("broken.py", &long(BROKEN_PY, "X = 1\n"))
        .write("clean.ts", &long(CLEAN_TS, "export const x = 1;\n"))
        .write("clean.py", &long("def ok():\n    pass\n", "X = 1\n"));
    let read = |name: &str| {
        let event = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Read",
            "cwd": repo.root(),
            "tool_input": {"file_path": repo.root().join(name)},
        });
        refused(&hook_at_home(&event, home.path()))
    };
    for broken in ["broken.ts", "conflict.ts", "broken.py"] {
        assert_eq!(read(broken), None, "{broken}");
    }
    for clean in ["clean.ts", "clean.py"] {
        assert!(read(clean).is_some(), "{clean} is still refused");
    }
}
