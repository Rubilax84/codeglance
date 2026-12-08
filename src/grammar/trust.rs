//! What a grammar library must be before it is loaded: a regular file, in a
//! folder and with an owner nobody else can swap it under, whose bytes hash
//! to the sum the manifest pins; and, once loaded, a grammar of an ABI this
//! tree-sitter reads.

use crate::hash::sha256;
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::Path;
use tree_sitter::{LANGUAGE_VERSION, MIN_COMPATIBLE_LANGUAGE_VERSION};

/// The bits that let the group or everyone write.
const OTHERS_WRITE: u32 = 0o022;
const ROOT: u32 = 0;
const MODE_BITS: u32 = 0o7777;

/// The library at `path` when it may be loaded: why not, otherwise.
#[cfg(unix)]
pub fn vet(path: &Path, sum: &str) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let me = rustix::process::geteuid().as_raw();
    let dir = path.parent().ok_or("it has no folder")?;
    let folder = fs::metadata(dir).map_err(|e| format!("its folder: {e}"))?;
    guard("its folder", &folder, me)?;
    let link = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !link.file_type().is_file() {
        return Err("it is not a regular file (a link or a folder)".into());
    }
    guard("it", &link, me)?;
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let opened = file.metadata().map_err(|e| e.to_string())?;
    if (opened.dev(), opened.ino()) != (link.dev(), link.ino()) {
        return Err("it was replaced while it was checked".into());
    }
    let mut bytes = Vec::with_capacity(usize::try_from(opened.len()).unwrap_or(0));
    file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    matches(&bytes, sum)
}

#[cfg(not(unix))]
pub fn vet(_path: &Path, _sum: &str) -> Result<(), String> {
    Err("grammars are loaded on Unix only".into())
}

/// A folder about to receive a library: one it would be refused from is
/// refused before anything is written.
#[cfg(unix)]
pub fn vet_folder(dir: &Path) -> Result<(), String> {
    let me = rustix::process::geteuid().as_raw();
    let folder = fs::metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    guard(&dir.display().to_string(), &folder, me)
}

#[cfg(not(unix))]
pub fn vet_folder(_dir: &Path) -> Result<(), String> {
    Err("grammars are loaded on Unix only".into())
}

/// Whether `bytes` are the library the manifest pins.
pub fn matches(bytes: &[u8], sum: &str) -> Result<(), String> {
    let actual = sha256(bytes);
    match actual == sum {
        true => Ok(()),
        false => Err(format!(
            "its SHA-256 is {actual}, not the {sum} this codeglance trusts"
        )),
    }
}

#[cfg(unix)]
fn guard(what: &str, meta: &Metadata, me: u32) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    if !trusted_owner(meta.uid(), me) {
        return Err(format!(
            "{what} belongs to user {}, neither you nor root",
            meta.uid()
        ));
    }
    if others_may_write(meta.mode()) {
        return Err(format!(
            "{what} may be written by others (mode {:o})",
            meta.mode() & MODE_BITS
        ));
    }
    Ok(())
}

/// Only the user codeglance runs as, or root, may own a library or its folder.
pub fn trusted_owner(owner: u32, me: u32) -> bool {
    owner == me || owner == ROOT
}

pub fn others_may_write(mode: u32) -> bool {
    mode & OTHERS_WRITE != 0
}

/// Whether this tree-sitter reads a grammar generated for `abi`.
pub fn abi_supported(abi: usize) -> bool {
    (MIN_COMPATIBLE_LANGUAGE_VERSION..=LANGUAGE_VERSION).contains(&abi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_user_or_root_is_a_trusted_owner() {
        assert!(trusted_owner(501, 501));
        assert!(trusted_owner(ROOT, 501));
        assert!(!trusted_owner(502, 501));
        assert!(trusted_owner(ROOT, ROOT));
    }

    #[test]
    fn group_or_world_write_is_others_writing() {
        assert!(!others_may_write(0o100644));
        assert!(!others_may_write(0o40755));
        assert!(!others_may_write(0o600));
        assert!(others_may_write(0o664), "group");
        assert!(others_may_write(0o646), "world");
        assert!(
            others_may_write(0o41777),
            "a sticky /tmp is still everyone's"
        );
    }

    #[test]
    fn an_abi_outside_what_tree_sitter_reads_is_refused() {
        assert!(abi_supported(LANGUAGE_VERSION));
        assert!(abi_supported(MIN_COMPATIBLE_LANGUAGE_VERSION));
        assert!(!abi_supported(MIN_COMPATIBLE_LANGUAGE_VERSION - 1));
        assert!(!abi_supported(LANGUAGE_VERSION + 1));
        assert!(!abi_supported(0));
    }

    #[test]
    fn bytes_match_only_their_own_sum() {
        let sum = sha256(b"library");
        assert!(matches(b"library", &sum).is_ok());
        let refused = matches(b"librarz", &sum).unwrap_err();
        assert!(refused.contains(&sum), "{refused}");
    }
}
