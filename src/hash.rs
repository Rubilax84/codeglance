//! The ids of content: the one git gives a file, the SHA-256 that pins a
//! download, and the key a folder is kept under for a path.

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// How much of a file is hashed at a time.
const CHUNK: usize = 1 << 16;
/// How many hex digits of a path's hash name its folder.
const PATH_KEY_CHARS: usize = 16;

/// The git blob id of `bytes`: the sha1 of `blob <len>\0` and the bytes,
/// the same as `git hash-object`.
pub fn blob_sha1(bytes: &[u8]) -> String {
    let mut hasher = sha1_smol::Sha1::new();
    hasher.update(format!("blob {}\0", bytes.len()).as_bytes());
    hasher.update(bytes);
    hasher.digest().to_string()
}

/// `claimed` when it is the blob id of `bytes`, the only id a cache keeps
/// an entry under: an index that names a file by another blob's id (an
/// unwatched entry, a crafted index) never writes an entry another
/// repository, or another file, would read as that blob's.
pub fn verified<'c>(claimed: &'c str, bytes: &[u8]) -> Option<&'c str> {
    (blob_sha1(bytes) == claimed).then_some(claimed)
}

/// The SHA-256 of `bytes` in lowercase hex, as `shasum -a 256` prints it.
pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// The SHA-256 of a file read a chunk at a time: a model is too large to
/// hold whole.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; CHUNK];
    loop {
        match file.read(&mut chunk)? {
            0 => return Ok(hex(&hasher.finalize())),
            read => hasher.update(&chunk[..read]),
        }
    }
}

/// What a folder kept for `path` is named: the first hex of the sha1 of its
/// real path, byte for byte, so two names of one folder share it and two
/// folders never do, however their names are spelled.
pub fn path_key(path: &Path) -> String {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let digest = sha1_smol::Sha1::from(path_bytes(&real)).digest();
    digest.to_string()[..PATH_KEY_CHARS].to_owned()
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec()
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
