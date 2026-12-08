//! Every git call the guard makes runs nothing the repository configures:
//! no file system monitor on reading the index, no clean filter on hashing
//! the working tree, whichever take the commit has.

use super::Place;
use std::fs;
use std::path::Path;

/// Arms `place` with a monitor and a filter that each leave a mark in
/// `marks`, and proves plain git runs them.
fn trap(place: &Place, marks: &Path) {
    let mark = |name: &str| marks.join(name).display().to_string();
    place.git(&[
        "config",
        "core.fsmonitor",
        &format!("touch '{}'; false", mark("fsmonitor")),
    ]);
    place.git(&[
        "config",
        "filter.trap.clean",
        &format!("touch '{}'; cat", mark("clean")),
    ]);
    place.git(&["config", "filter.trap.required", "true"]);
    fs::write(place.root.join(".gitattributes"), "*.ts filter=trap\n").unwrap();
    // Of the same size, so that git has to hash it to see the change.
    place.change("return 1;", "return 2;");
    place.git(&["status", "--porcelain"]);
    assert_eq!(ran(marks), ["clean", "fsmonitor"], "git itself runs them");
    clear(marks);
}

fn clear(marks: &Path) {
    for name in ran(marks) {
        fs::remove_file(marks.join(name)).unwrap();
    }
}

fn ran(marks: &Path) -> Vec<String> {
    let mut ran: Vec<String> = fs::read_dir(marks)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    ran.sort();
    ran
}

#[test]
fn no_take_runs_a_program_the_repository_configures() {
    let place = Place::new();
    let marks = tempfile::tempdir().unwrap();
    place.claim("codex 9", "a.ts#Cart.total");
    trap(&place, marks.path());
    assert!(
        place.refusal("git commit -a -m x").is_some(),
        "the working tree against HEAD"
    );
    assert!(place.refusal("git commit -m y a.ts").is_some(), "by path");
    assert_eq!(ran(marks.path()), Vec::<String>::new());
    place.git(&["add", "a.ts"]);
    clear(marks.path());
    assert!(place.refusal("git commit -m z").is_some(), "staged");
    assert_eq!(ran(marks.path()), Vec::<String>::new());
}
