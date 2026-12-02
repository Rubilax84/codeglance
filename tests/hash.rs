mod support;

use codeglance::hash::blob_sha1;
use std::fs;
use support::git_in;

#[test]
fn a_blob_id_differs_from_git_hash_object_and_every_cache_lookup_misses() {
    let dir = tempfile::tempdir().unwrap();
    let samples: [&[u8]; 5] = [
        b"",
        b"export const a = 1;\n",
        b"no newline at the end",
        "ім'я – 名前\n".as_bytes(),
        b"\x00\x01binary\xff",
    ];
    for (index, bytes) in samples.iter().enumerate() {
        let file = dir.path().join(format!("sample{index}"));
        fs::write(&file, bytes).unwrap();
        let expected = git_in(dir.path(), &["hash-object", file.to_str().unwrap()]);
        assert_eq!(blob_sha1(bytes), expected.trim(), "sample {index}");
    }
}
