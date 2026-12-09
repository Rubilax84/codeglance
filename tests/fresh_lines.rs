//! A file edited is read again at the next call: find_symbol and map_file
//! right after an edit give the lines it has now, also for an edit that
//! keeps the file's size, and one that keeps its modification time too.

mod support;

use serde_json::json;
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::time::SystemTime;
use support::TempRepo;
use support::mcp_client::Client;

/// `lines` lines of comment, then the function: each comment line is as
/// long as `PAD`, so trading one for blank lines keeps the size.
const PAD: &str = "//........\n";
const BODY: &str = "export function total() {\n  return 1;\n}\n";

fn padded(comments: usize, blanks: usize) -> String {
    format!(
        "{}{}{BODY}",
        PAD.repeat(comments),
        "\n".repeat(blanks * PAD.len())
    )
}

fn modified(path: &Path) -> SystemTime {
    File::open(path)
        .unwrap()
        .metadata()
        .unwrap()
        .modified()
        .unwrap()
}

/// Writes `text` over `path` and sets its modification time to `at`.
fn write_at(path: &Path, text: &str, at: SystemTime) {
    std::fs::write(path, text).unwrap();
    OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(at)
        .unwrap();
}

/// What find_symbol and map_file say of `total`.
fn asked(client: &mut Client, id: u64) -> (String, String) {
    let (failed, found) = client.call(id, "find_symbol", json!({"name": "total"}));
    assert!(!failed, "{found}");
    let (failed, outline) = client.call(id + 1, "map_file", json!({"path": "src/a.ts"}));
    assert!(!failed, "{outline}");
    (found, outline)
}

fn assert_at(client: &mut Client, id: u64, line: usize, why: &str) {
    let (found, outline) = asked(client, id);
    assert!(
        found.contains(&format!("src/a.ts:{line}  function  total")),
        "{why}: {found}"
    );
    assert!(
        outline.contains(&format!("export function total L{line}-{}", line + 2)),
        "{why}: {outline}"
    );
}

#[test]
fn find_symbol_and_map_file_give_the_lines_an_edit_left_at_once() {
    let repo = TempRepo::new();
    repo.write("src/a.ts", &padded(2, 0)).commit();
    let file = repo.root().join("src/a.ts");
    let mut client = Client::start(&repo);
    client.initialize();
    assert_at(&mut client, 2, 3, "as committed");

    std::fs::write(&file, padded(6, 0)).unwrap();
    assert_at(&mut client, 4, 7, "lines added, right after");

    let before = modified(&file);
    write_at(&file, &padded(5, 1), before);
    assert_eq!(
        std::fs::metadata(&file).unwrap().len() as usize,
        padded(6, 0).len()
    );
    assert_at(
        &mut client,
        6,
        5 + PAD.len() + 1,
        "the same size and the same time, uncommitted",
    );

    repo.write("src/a.ts", &padded(3, 0)).commit();
    let committed = modified(&file);
    assert_at(&mut client, 8, 4, "committed again");
    write_at(&file, &padded(2, 1), committed);
    assert_at(
        &mut client,
        10,
        2 + PAD.len() + 1,
        "a committed file edited at the same size and time",
    );
    client.finish();
}
