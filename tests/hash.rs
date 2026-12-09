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

#[test]
fn a_sha256_is_what_shasum_prints_whole_or_read_in_chunks() {
    use codeglance::hash::{sha256, sha256_file};
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    // Past one chunk of the file reader, and not a multiple of it.
    let large: Vec<u8> = (0..200_003u32).map(|n| (n % 251) as u8).collect();
    for (index, bytes) in [&b""[..], b"abc", &large].iter().enumerate() {
        let file = dir.path().join(format!("sample{index}"));
        fs::write(&file, bytes).unwrap();
        let printed = Command::new("shasum")
            .args(["-a", "256"])
            .arg(&file)
            .output()
            .unwrap();
        let expected = String::from_utf8_lossy(&printed.stdout);
        let expected = expected.split_whitespace().next().unwrap();
        assert_eq!(sha256(bytes), expected, "sample {index}");
        assert_eq!(
            sha256_file(&file).unwrap(),
            expected,
            "sample {index} from its file"
        );
    }
    assert!(sha256_file(&dir.path().join("missing")).is_err());
}

#[test]
fn a_file_s_blob_id_read_in_chunks_is_git_s_and_that_of_its_bytes() {
    use codeglance::hash::blob_sha1_file;
    let dir = tempfile::tempdir().unwrap();
    // Past one chunk of the file reader, and not a multiple of it.
    let large: Vec<u8> = (0..200_003u32).map(|n| (n % 251) as u8).collect();
    for (index, bytes) in [&b""[..], b"abc", &large].iter().enumerate() {
        let file = dir.path().join(format!("sample{index}"));
        fs::write(&file, bytes).unwrap();
        let expected = git_in(dir.path(), &["hash-object", file.to_str().unwrap()]);
        assert_eq!(
            blob_sha1_file(fs::File::open(&file).unwrap()).unwrap(),
            expected.trim(),
            "{index}"
        );
        assert_eq!(
            blob_sha1_file(fs::File::open(&file).unwrap()).unwrap(),
            blob_sha1(bytes),
            "{index}"
        );
    }
}
