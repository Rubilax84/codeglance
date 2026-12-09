mod support;

use codeglance::cache::{PRUNE_AGE, PRUNE_DAYS};
use codeglance::chunk::Span;
use codeglance::vectors::{DiskVectors, FileVectors, MemoryVectors, VectorCache};
use std::fs::{self, File};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use support::TempRepo;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const OTHER_SHA: &str = "fedcba9876543210fedcba9876543210fedcba98";
const SPACE: &str = "fake-1.chunks1";

fn vectors() -> FileVectors {
    let span = |start_line, name: &str| Span {
        start_line,
        end_line: start_line + 2,
        kind: "function".into(),
        name: name.into(),
    };
    FileVectors::new(
        3,
        vec![span(1, "a"), span(5, "b")],
        &[vec![0.6, 0.8, 0.0], vec![0.0, 0.1, 0.99]],
    )
    .unwrap()
}

/// A well-formed entry of zero dimensions.
fn no_dims() -> Vec<u8> {
    let header = br#"{"dims":0,"spans":[]}"#;
    let len = u32::try_from(header.len()).unwrap().to_le_bytes();
    [b"CGV1".as_slice(), &len, header].concat()
}

/// Dimensions whose product with the span count overflows.
fn huge_dims() -> Vec<u8> {
    let span = r#"{"start_line":1,"end_line":1,"kind":"const","name":"a"}"#;
    let header = format!(
        r#"{{"dims":{},"spans":[{span},{span}]}}"#,
        usize::MAX / 2 + 1
    );
    let len = u32::try_from(header.len()).unwrap().to_le_bytes();
    [b"CGV1".as_slice(), &len, header.as_bytes()].concat()
}

fn entry(repo: &TempRepo, sha: &str, space: &str) -> PathBuf {
    repo.cache_folder("vectors-v1")
        .join(&sha[..2])
        .join(format!("{sha}.{space}.vec"))
}

#[test]
fn vectors_on_disk_are_found_by_blob_and_space_only() {
    let repo = TempRepo::new();
    let cache = DiskVectors::new(&repo.cache());
    assert_eq!(cache.get(SPACE, SHA), None);
    cache.put(SPACE, SHA, &vectors());
    assert!(entry(&repo, SHA, SPACE).is_file());
    assert_eq!(
        cache.get(SPACE, SHA),
        Some(vectors()),
        "a hit, values in f16"
    );
    assert_eq!(cache.get(SPACE, OTHER_SHA), None, "another blob misses");
    assert_eq!(
        cache.get("fake-2.chunks1", SHA),
        None,
        "another space misses"
    );
    assert!(
        !entry(&repo, SHA, SPACE).starts_with(repo.root()),
        "outside it"
    );
    assert_eq!(repo.git(&["status", "--porcelain", "--ignored"]), "");
}

#[test]
fn a_corrupt_entry_is_a_miss_and_is_written_again() {
    let repo = TempRepo::new();
    let cache = DiskVectors::new(&repo.cache());
    cache.put(SPACE, SHA, &vectors());
    let path = entry(&repo, SHA, SPACE);
    let good = fs::read(&path).unwrap();
    let broken: Vec<Vec<u8>> = vec![
        b"garbage".to_vec(),
        Vec::new(),
        good[..good.len() - 1].to_vec(),
        [good.as_slice(), &[0, 0]].concat(),
        [b"XXXX".as_slice(), &good[4..]].concat(),
        [&good[..4], &u32::MAX.to_le_bytes(), &good[8..]].concat(),
        [&good[..8], b"x".as_slice(), &good[9..]].concat(),
        no_dims(),
        huge_dims(),
    ];
    for bytes in broken {
        fs::write(&path, &bytes).unwrap();
        assert_eq!(cache.get(SPACE, SHA), None, "{bytes:?}");
    }
    cache.put(SPACE, SHA, &vectors());
    assert_eq!(cache.get(SPACE, SHA), Some(vectors()));
}

#[test]
fn a_key_that_could_name_another_path_is_never_written() {
    let repo = TempRepo::new();
    let cache = DiskVectors::new(&repo.cache());
    cache.put("../escape", SHA, &vectors());
    cache.put(SPACE, "../../etc/passwd", &vectors());
    cache.put("", SHA, &vectors());
    assert!(
        !repo.cache().path().unwrap().exists(),
        "nothing was written"
    );
    assert_eq!(cache.get("../escape", SHA), None);
}

#[test]
fn vectors_whose_counts_do_not_match_are_refused() {
    let span = Span {
        start_line: 1,
        end_line: 1,
        kind: "const".into(),
        name: "a".into(),
    };
    assert!(FileVectors::new(2, vec![span.clone()], &[]).is_none());
    assert!(FileVectors::new(2, vec![span.clone()], &[vec![1.0]]).is_none());
    assert!(FileVectors::new(0, Vec::new(), &[]).is_none());
    assert!(
        FileVectors::new(2, Vec::new(), &[]).is_some(),
        "a file without chunks"
    );
}

#[test]
fn memory_vectors_hit_and_miss_like_the_disk() {
    let cache = MemoryVectors::default();
    cache.put(SPACE, SHA, &vectors());
    assert_eq!(cache.get(SPACE, SHA), Some(vectors()));
    assert_eq!(cache.get(SPACE, OTHER_SHA), None);
    assert_eq!(cache.get("other", SHA), None);
}

#[test]
fn old_vectors_are_pruned_and_fresh_ones_kept() {
    let repo = TempRepo::new();
    let cache = DiskVectors::new(&repo.cache());
    cache.put(SPACE, SHA, &vectors());
    cache.put(SPACE, OTHER_SHA, &vectors());
    let old = SystemTime::now() - PRUNE_AGE - Duration::from_secs(60);
    File::options()
        .write(true)
        .open(entry(&repo, SHA, SPACE))
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert_eq!(cache.prune(PRUNE_AGE), 1);
    assert_eq!(cache.get(SPACE, SHA), None);
    assert_eq!(cache.get(SPACE, OTHER_SHA), Some(vectors()));
}

/// Vectors a model made for an unchanged file are read for months: a read
/// keeps them, so the prune takes only what nobody read for its age.
#[test]
fn vectors_that_are_read_are_kept_by_the_prune() {
    let repo = TempRepo::new();
    let cache = DiskVectors::new(&repo.cache());
    cache.put(SPACE, SHA, &vectors());
    cache.put(SPACE, OTHER_SHA, &vectors());
    let age = |sha: &str| {
        let modified = fs::metadata(entry(&repo, sha, SPACE))
            .unwrap()
            .modified()
            .unwrap();
        SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default()
    };
    let set = |sha: &str, ago: Duration| {
        File::options()
            .write(true)
            .open(entry(&repo, sha, SPACE))
            .unwrap()
            .set_modified(SystemTime::now() - ago)
            .unwrap();
    };
    let days = |n: u64| Duration::from_secs(n * 24 * 60 * 60);
    set(SHA, days(PRUNE_DAYS - 1));
    set(OTHER_SHA, days(PRUNE_DAYS - 1));
    assert_eq!(cache.get(SPACE, SHA), Some(vectors()));
    assert!(age(SHA) < Duration::from_secs(60), "the read moved it on");
    assert_eq!(cache.prune(days(PRUNE_DAYS - 2)), 1);
    assert_eq!(cache.get(SPACE, SHA), Some(vectors()));
    assert_eq!(cache.get(SPACE, OTHER_SHA), None, "the unread one went");

    let hours = |n: u64| Duration::from_secs(n * 60 * 60);
    set(SHA, hours(3));
    assert_eq!(cache.get(SPACE, SHA), Some(vectors()));
    assert!(age(SHA) >= hours(3), "a read within a day writes nothing");
}
