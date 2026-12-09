//! A file past `MAX_PARSE_BYTES` is told by its length and never read: an
//! untracked dump of gigabytes would otherwise be held whole in memory on
//! every scan, the hook before each grep included.

mod support;

use codeglance::index::Index;
use codeglance::outline::{LARGE, Outliners};
use codeglance::outlines::{MAX_PARSE_BYTES, Outlines};
use codeglance::repo::read_unless_large;
use codeglance::vectors::MemoryVectors;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use support::{FakeEmbedder, TempRepo};

/// Far more than memory holds; sparse, so it costs no disk.
const HUGE: u64 = 1 << 40;

/// A sparse file of `len` bytes at `path` that cannot be opened: a read of
/// it fails, so an answer about it proves it was never read.
fn sealed(path: &Path, len: u64) {
    File::create(path).unwrap().set_len(len).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
}

/// `count` lines of text, past the cap.
fn lines_past_the_cap() -> (String, usize) {
    let count = MAX_PARSE_BYTES / 2 + 1;
    ("x\n".repeat(count), count)
}

#[test]
fn an_untracked_file_larger_than_memory_is_mapped_without_being_opened() {
    let repo = TempRepo::new();
    repo.write("src/a.ts", "export const a = 1;\n").commit();
    sealed(&repo.root().join("dump.sql"), HUGE);
    sealed(&repo.root().join("src/huge.ts"), HUGE);
    let (tools, _) = repo.tools();
    let map = tools.map_project(".", None).unwrap();
    assert!(map.contains("dump.sql  large"), "{map}");
    assert!(map.contains("huge.ts  large"), "{map}");
    assert_eq!(
        tools.map_file("src/huge.ts").unwrap(),
        "too large to outline: over 1 MiB"
    );
    assert!(tools.find_symbol("a", None).unwrap().contains("src/a.ts"));
}

#[test]
fn a_known_file_past_the_cap_is_refused_unread_and_one_within_it_is_read() {
    let repo = TempRepo::new();
    repo.write("small.ts", "export const a = 1;\n").commit();
    sealed(&repo.root().join("dump.sql"), HUGE);
    let scanned = repo.scan();
    let error = scanned.read("dump.sql").unwrap_err().to_string();
    assert!(
        error.contains("past the 1048576 codeglance reads"),
        "{error}"
    );
    assert_eq!(read_unless_large(&scanned, "dump.sql").unwrap(), None);
    assert_eq!(
        read_unless_large(&scanned, "small.ts").unwrap().as_deref(),
        Some(&b"export const a = 1;\n"[..])
    );
    let gone = read_unless_large(&scanned, "nowhere.ts").unwrap_err();
    assert!(gone.to_string().contains("not a file git knows"), "{gone}");
}

/// Its lines would be counted had it been read: none are, whether it is
/// untracked (hashed from disk) or clean with no outline cached.
#[test]
fn a_file_past_the_cap_has_no_lines_counted_clean_or_changed() {
    let repo = TempRepo::new();
    let (text, _) = lines_past_the_cap();
    repo.write("clean.ts", &text).commit();
    repo.write("changed.ts", &text);
    let scanned = repo.scan();
    let outlines = Outlines::new(
        Box::new(codeglance::cache::MemoryCache::default()),
        Outliners::code(),
    );
    for path in ["clean.ts", "changed.ts"] {
        let outline = outlines.of(&scanned, path).unwrap();
        assert_eq!(outline.parsed_as, LARGE, "{path}");
        assert_eq!(outline.lines, 0, "{path}: it was read");
    }
}

/// The cap is the last byte read: one byte under is outlined as usual.
#[test]
fn a_file_at_the_cap_is_read_and_its_lines_counted() {
    let repo = TempRepo::new();
    let text = "x\n".repeat(MAX_PARSE_BYTES / 2);
    repo.write("edge.txt", &text);
    let scanned = repo.scan();
    let (tools, _) = repo.tools();
    assert_eq!(scanned.read("edge.txt").unwrap().len(), MAX_PARSE_BYTES);
    assert_eq!(
        tools.map_file("edge.txt").unwrap(),
        format!("{} lines", MAX_PARSE_BYTES / 2)
    );
}

#[test]
fn a_source_file_past_the_cap_has_no_chunks_and_search_goes_on() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function total() { return 1; }\n")
        .commit();
    sealed(&repo.root().join("huge.ts"), HUGE);
    let scanned = repo.scan();
    let index = Index::new(
        Outlines::new(
            Box::new(codeglance::cache::MemoryCache::default()),
            Outliners::code(),
        ),
        Arc::new(MemoryVectors::default()),
        FakeEmbedder::new("fake"),
    );
    let vectors = index.build(&scanned, "huge.ts").unwrap();
    assert!(vectors.spans().is_empty());
    assert!(!index.build(&scanned, "a.ts").unwrap().spans().is_empty());
}

/// A changed file's blob id is hashed a chunk at a time, so its length is
/// no limit: the id of a file past the cap is git's.
#[test]
fn a_changed_file_past_the_cap_has_git_s_blob_id() {
    let repo = TempRepo::new();
    let (text, _) = lines_past_the_cap();
    repo.write("big.ts", &text);
    let expected = repo.git(&["hash-object", "big.ts"]);
    assert_eq!(repo.scan().blob_id("big.ts").unwrap(), expected.trim());
}
