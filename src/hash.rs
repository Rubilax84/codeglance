//! The id git gives a file's content.

/// The git blob id of `bytes`: the sha1 of `blob <len>\0` and the bytes,
/// the same as `git hash-object`.
pub fn blob_sha1(bytes: &[u8]) -> String {
    let mut hasher = sha1_smol::Sha1::new();
    hasher.update(format!("blob {}\0", bytes.len()).as_bytes());
    hasher.update(bytes);
    hasher.digest().to_string()
}
