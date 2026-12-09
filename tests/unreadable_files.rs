//! A known file that cannot be read now - replaced by a symlink or a FIFO
//! since git looked, or of mode 000 - is set aside as unreadable and named
//! so; every other file is still answered, by map, find, read and review.
//! A file past `MAX_PARSE_BYTES` is named the same way by find and read,
//! and a grep's definitions are not answered over either.

mod support;

use codeglance::cache::MemoryCache;
use codeglance::find::Asked;
use codeglance::index::Index;
use codeglance::outline::{Outliners, SymbolKind};
use codeglance::outlines::{MAX_PARSE_BYTES, Outlines};
use codeglance::review::Review;
use codeglance::tools::Exact;
use codeglance::vectors::MemoryVectors;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use support::{FakeEmbedder, TempRepo};

const UNREAD_LINE: &str = "not read: 1 unreadable (bad.ts)";

#[derive(Debug, Clone, Copy)]
enum Swap {
    Symlink,
    Fifo,
    Unpermitted,
}

const SWAPS: [Swap; 3] = [Swap::Symlink, Swap::Fifo, Swap::Unpermitted];

/// `good.ts` and `bad.ts` committed, `good.ts` then grown by `added` and
/// `bad.ts` swapped for what `swap` makes of it.
fn repo_with(swap: Swap) -> TempRepo {
    let repo = TempRepo::new();
    repo.write("good.ts", "export function good() {}\n")
        .write("bad.ts", "export function bad() {}\n")
        .commit();
    repo.write(
        "good.ts",
        "export function good() {}\nexport function added() {}\n",
    );
    let bad = repo.root().join("bad.ts");
    match swap {
        Swap::Symlink => {
            fs::remove_file(&bad).unwrap();
            std::os::unix::fs::symlink("good.ts", &bad).unwrap();
        }
        Swap::Fifo => {
            fs::remove_file(&bad).unwrap();
            let made = std::process::Command::new("mkfifo")
                .arg(&bad)
                .status()
                .unwrap();
            assert!(made.success());
        }
        Swap::Unpermitted => {
            fs::set_permissions(&bad, fs::Permissions::from_mode(0o000)).unwrap();
        }
    }
    repo
}

#[test]
fn map_names_an_unreadable_file_and_lists_the_rest() {
    for swap in SWAPS {
        let repo = repo_with(swap);
        let (tools, _) = repo.tools();
        let map = tools.map_project(".", None).unwrap();
        assert!(map.contains("bad.ts  unreadable"), "{swap:?}: {map}");
        assert!(map.contains("function added"), "{swap:?}: {map}");
        let file = tools.map_file("bad.ts").unwrap();
        assert!(file.starts_with("unreadable"), "{swap:?}: {file}");
    }
}

#[test]
fn find_and_read_answer_from_the_rest_and_name_the_unreadable_file() {
    for swap in SWAPS {
        let repo = repo_with(swap);
        let (tools, _) = repo.tools();
        let found = tools.find_symbol("good", None).unwrap();
        assert!(found.starts_with("good.ts:1"), "{swap:?}: {found}");
        assert!(found.ends_with(UNREAD_LINE), "{swap:?}: {found}");
        let read = tools.read_symbol("added", None).unwrap();
        assert!(read.contains("export function added"), "{swap:?}: {read}");
        assert!(read.ends_with(UNREAD_LINE), "{swap:?}: {read}");
        let none = tools.read_symbol("bad", None).unwrap();
        assert_eq!(none, format!("no definition of `bad`\n{UNREAD_LINE}"));
    }
}

#[test]
fn review_answers_the_change_and_names_the_unreadable_file() {
    for swap in SWAPS {
        let repo = repo_with(swap);
        let review = Review::standard(repo.root().to_path_buf())
            .review("HEAD")
            .unwrap();
        assert!(review.contains("function  added"), "{swap:?}: {review}");
        assert!(review.contains(UNREAD_LINE), "{swap:?}: {review}");
    }
}

/// Search cuts no chunk from an unreadable file, and goes on with the
/// rest; a path git does not list is still an error.
#[test]
fn search_has_no_chunks_of_an_unreadable_file() {
    for swap in SWAPS {
        let repo = repo_with(swap);
        let scanned = repo.scan();
        let index = Index::new(
            Outlines::new(Box::<MemoryCache>::default(), Outliners::code()),
            Arc::new(MemoryVectors::default()),
            FakeEmbedder::new("fake"),
        );
        let vectors = index.build(&scanned, "bad.ts").unwrap();
        assert!(vectors.spans().is_empty(), "{swap:?}");
        let good = index.build(&scanned, "good.ts").unwrap();
        assert!(!good.spans().is_empty(), "{swap:?}");
        assert!(index.build(&scanned, "gone.ts").is_err());
    }
}

/// Every file readable: no line about files not read.
#[test]
fn with_every_file_read_no_such_line_is_added() {
    let repo = TempRepo::new();
    repo.write("good.ts", "export function good() {}\n")
        .commit();
    repo.write(
        "good.ts",
        "export function good() {}\nexport function b() {}\n",
    );
    let (tools, _) = repo.tools();
    assert_eq!(
        tools.find_symbol("good", None).unwrap(),
        "good.ts:1  function  good"
    );
    let review = Review::standard(repo.root().to_path_buf())
        .review("HEAD")
        .unwrap();
    assert!(!review.contains("not read"), "{review}");
}

/// A definition in a file too large to outline is one no answer holds:
/// find and read say the file was not read, and a grep for it is not
/// answered as found nowhere.
#[test]
fn a_file_too_large_to_outline_is_named_and_a_grep_over_it_runs() {
    let repo = TempRepo::new();
    let large = format!(
        "export function hidden() {{}}\n{}",
        "// x\n".repeat(MAX_PARSE_BYTES / 5 + 1)
    );
    repo.write("small.ts", "export const small = 1;\n")
        .write("big.js", &large)
        .commit();
    let (tools, _) = repo.tools();
    let line = "not read: 1 over 1 MiB (big.js)";
    assert_eq!(
        tools.find_symbol("hidden", None).unwrap(),
        format!("no definition of `hidden`\n{line}")
    );
    assert_eq!(
        tools.read_symbol("hidden", None).unwrap(),
        format!("no definition of `hidden`\n{line}")
    );
    let asked = |name| Asked {
        name,
        kinds: &[SymbolKind::Function],
        longer: false,
    };
    let repo_now = repo.scan();
    let everywhere = |_: &str| true;
    let exact = tools.exact_definitions(&repo_now, asked("hidden"), None, &everywhere);
    assert_eq!(exact.unwrap(), Exact::Unknown);
    let only_small = |path: &str| path == "small.ts";
    let exact = tools.exact_definitions(&repo_now, asked("hidden"), None, &only_small);
    assert_eq!(
        exact.unwrap(),
        Exact::Nowhere,
        "the large file is not searched"
    );
}
