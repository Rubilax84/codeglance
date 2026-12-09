//! `grammar add` vets the user's grammar folder before it downloads into
//! it: a folder others may write is refused with nothing fetched, and a
//! sound one is downloaded into and installed from. A `file://` address
//! stands in for the network.

#![cfg(unix)]

use codeglance::grammar::manifest::{Entry, Manifest};
use codeglance::grammar::store::Dirs;
use codeglance::hash::sha256;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const LIBRARY: &[u8] = b"pretend library bytes";

fn manifest() -> Manifest {
    Manifest::parse(&format!(
        r#"{{"grammars": [{{"language": "csharp", "name": "C#", "source": "tree-sitter-c-sharp",
        "version": "0.24.0", "symbol": "tree_sitter_c_sharp", "abi": 15, "extensions": ["cs"],
        "platforms": {{"aarch64-apple-darwin": {{"url": "https://h/x", "sha256": "{}"}}}}}}]}}"#,
        sha256(LIBRARY)
    ))
    .unwrap()
}

fn entry(manifest: &Manifest) -> &Entry {
    manifest.entry("csharp").unwrap()
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// A temporary folder with the library to download and a grammar folder
/// of `mode`.
fn setup(mode: u32) -> (tempfile::TempDir, String, Dirs) {
    let root = tempfile::tempdir().unwrap();
    let served = root.path().join("served.dylib");
    fs::write(&served, LIBRARY).unwrap();
    let grammars = root.path().join("grammars");
    fs::create_dir(&grammars).unwrap();
    chmod(&grammars, mode);
    let url = format!("file://{}", served.display());
    let dirs = Dirs {
        user: Some(grammars),
        shared: None,
    };
    (root, url, dirs)
}

#[test]
fn a_folder_others_may_write_is_refused_before_anything_is_downloaded() {
    let (_root, url, dirs) = setup(0o777);
    let manifest = manifest();
    // A sum the download would not match: had curl run, the refusal would
    // be the sum's, not the folder's.
    let error = dirs
        .download(entry(&manifest), &url, "ff")
        .unwrap_err()
        .to_string();
    assert!(error.contains("would be refused"), "{error}");
    assert!(!error.contains("nothing was installed"), "{error}");
    let installed = dirs.install(entry(&manifest), &sha256(LIBRARY), LIBRARY);
    let error = installed.unwrap_err().to_string();
    assert!(
        error.contains("would be refused"),
        "a file at hand too: {error}"
    );
    let left = fs::read_dir(dirs.user.as_ref().unwrap()).unwrap().count();
    assert_eq!(left, 0);
}

#[test]
fn a_sound_folder_is_downloaded_into_and_a_wrong_sum_installs_nothing() {
    let (_root, url, dirs) = setup(0o755);
    let manifest = manifest();
    let error = dirs
        .download(entry(&manifest), &url, "ff")
        .unwrap_err()
        .to_string();
    assert!(error.contains("nothing was installed"), "{error}");
    assert_eq!(
        fs::read_dir(dirs.user.as_ref().unwrap()).unwrap().count(),
        0
    );
    let installed = dirs
        .download(entry(&manifest), &url, &sha256(LIBRARY))
        .unwrap();
    assert_eq!(fs::read(&installed).unwrap(), LIBRARY);
    assert_eq!(
        fs::read_dir(dirs.user.as_ref().unwrap()).unwrap().count(),
        1,
        "only the library, the download removed"
    );
}
