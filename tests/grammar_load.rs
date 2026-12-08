//! What a grammar library must be to be loaded, through the registry a
//! process keeps. The happy path loads the real C# library, built by
//! `scripts/build-grammars.sh csharp`, when `CODEGLANCE_CSHARP_LIBRARY`
//! names it:
//!
//!   CODEGLANCE_CSHARP_LIBRARY=target/grammars/tree-sitter-csharp-0.24.0-aarch64-apple-darwin.dylib \
//!     cargo test --test grammar_load

#![cfg(unix)]

use codeglance::grammar::manifest::{Manifest, PLATFORM};
use codeglance::grammar::store::Dirs;
use codeglance::grammar::{Grammars, Installed, Why};
use codeglance::hash::sha256;
use codeglance::outline::{CSharp, Loaded, Outliner};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const LIBRARY_ENV: &str = "CODEGLANCE_CSHARP_LIBRARY";
const HERE: Option<&str> = Some("aarch64-apple-darwin");
/// Bytes that hash to the sum a test manifest pins, and are no library.
const NOT_A_LIBRARY: &[u8] = b"not a library";

fn manifest(sum: &str) -> Manifest {
    Manifest::parse(&format!(
        r#"{{"grammars": [{{"language": "csharp", "name": "C#", "source": "tree-sitter-c-sharp",
        "version": "0.24.0", "symbol": "tree_sitter_c_sharp", "abi": 15, "extensions": ["cs"],
        "platforms": {{"aarch64-apple-darwin": {{"url": "https://h/x", "sha256": "{sum}"}},
        "x86_64-apple-darwin": {{"url": "https://h/y"}}}}}}]}}"#
    ))
    .unwrap()
}

/// A grammar folder (0755) holding `bytes` (0644) under the library's name.
struct Folder {
    _root: tempfile::TempDir,
    dir: PathBuf,
    file: PathBuf,
}

impl Folder {
    fn with(bytes: &[u8]) -> Folder {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("grammars");
        fs::create_dir(&dir).unwrap();
        chmod(&dir, 0o755);
        let file = dir.join(manifest(&sha256(bytes)).grammars[0].file_name());
        fs::write(&file, bytes).unwrap();
        chmod(&file, 0o644);
        Folder {
            _root: root,
            dir,
            file,
        }
    }

    fn user(&self) -> Dirs {
        Dirs {
            user: Some(self.dir.clone()),
            shared: None,
        }
    }
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn why(installed: &Installed) -> Why {
    installed.load("csharp").unwrap_err().why
}

fn refused(installed: &Installed) -> String {
    match why(installed) {
        Why::Refused(reason) => reason,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_platform_without_a_sum_is_not_available_and_nothing_is_read() {
    let folder = Folder::with(NOT_A_LIBRARY);
    let unreadable = Dirs {
        user: Some(folder.dir.join("never-read")),
        shared: None,
    };
    for platform in [
        Some("x86_64-apple-darwin"),
        Some("riscv64gc-unknown-linux-gnu"),
        None,
    ] {
        let installed = Installed::new(
            manifest(&sha256(NOT_A_LIBRARY)),
            platform,
            unreadable.clone(),
        );
        assert_eq!(why(&installed), Why::NotForPlatform, "{platform:?}");
    }
    let installed = Installed::new(
        manifest(&sha256(NOT_A_LIBRARY)),
        Some("x86_64-apple-darwin"),
        folder.user(),
    );
    let line = installed.load("csharp").unwrap_err().to_string();
    assert_eq!(line, "C# is not available for this platform");
}

#[test]
fn no_library_is_not_installed_and_says_how_to_add_it() {
    let folder = Folder::with(NOT_A_LIBRARY);
    fs::remove_file(&folder.file).unwrap();
    let installed = Installed::new(manifest(&sha256(NOT_A_LIBRARY)), HERE, folder.user());
    let unavailable = installed.load("csharp").unwrap_err();
    assert_eq!(unavailable.why, Why::NotInstalled);
    assert_eq!(
        unavailable.to_string(),
        "C# is not installed: codeglance grammar add csharp"
    );
    assert_eq!(
        installed.load("kotlin").unwrap_err().to_string(),
        "codeglance has no grammar for `kotlin`"
    );
}

#[test]
fn a_library_whose_sum_differs_is_refused() {
    let folder = Folder::with(b"a library someone changed");
    let installed = Installed::new(manifest(&sha256(NOT_A_LIBRARY)), HERE, folder.user());
    let reason = refused(&installed);
    assert!(
        reason.contains("SHA-256") && reason.contains(&sha256(NOT_A_LIBRARY)),
        "{reason}"
    );
    let line = installed.load("csharp").unwrap_err().to_string();
    assert!(
        line.ends_with("codeglance grammar add csharp installs it again"),
        "{line}"
    );
}

#[test]
fn a_library_others_may_write_is_refused() {
    for mode in [0o664, 0o646, 0o666] {
        let folder = Folder::with(NOT_A_LIBRARY);
        chmod(&folder.file, mode);
        let installed = Installed::new(manifest(&sha256(NOT_A_LIBRARY)), HERE, folder.user());
        let reason = refused(&installed);
        assert!(
            reason.contains("it may be written by others"),
            "{mode:o}: {reason}"
        );
    }
}

#[test]
fn a_folder_others_may_write_is_refused() {
    for mode in [0o775, 0o757, 0o1777] {
        let folder = Folder::with(NOT_A_LIBRARY);
        chmod(&folder.dir, mode);
        let installed = Installed::new(manifest(&sha256(NOT_A_LIBRARY)), HERE, folder.user());
        let reason = refused(&installed);
        chmod(&folder.dir, 0o755);
        assert!(
            reason.contains("its folder may be written by others"),
            "{mode:o}: {reason}"
        );
    }
}

#[test]
fn a_link_to_a_library_is_refused() {
    let folder = Folder::with(NOT_A_LIBRARY);
    let real = folder.dir.join("real.dylib");
    fs::rename(&folder.file, &real).unwrap();
    std::os::unix::fs::symlink(&real, &folder.file).unwrap();
    let installed = Installed::new(manifest(&sha256(NOT_A_LIBRARY)), HERE, folder.user());
    assert!(refused(&installed).contains("not a regular file"));
}

#[test]
fn the_right_bytes_that_are_no_library_fail_to_load() {
    let folder = Folder::with(NOT_A_LIBRARY);
    let installed = Installed::new(manifest(&sha256(NOT_A_LIBRARY)), HERE, folder.user());
    let reason = refused(&installed);
    assert!(reason.contains("cannot load it"), "{reason}");
    assert!(
        reason.starts_with(&folder.file.display().to_string()),
        "{reason}"
    );
}

#[test]
fn the_installs_folder_is_read_when_the_user_has_none() {
    let folder = Folder::with(NOT_A_LIBRARY);
    let dirs = Dirs {
        user: Some(folder.dir.join("missing")),
        shared: Some(folder.dir.clone()),
    };
    let installed = Installed::new(manifest(&sha256(NOT_A_LIBRARY)), HERE, dirs);
    assert!(refused(&installed).starts_with(&folder.file.display().to_string()));
}

#[test]
fn a_grammar_is_looked_for_once_a_process() {
    let folder = Folder::with(b"wrong");
    let installed = Installed::new(manifest(&sha256(NOT_A_LIBRARY)), HERE, folder.user());
    assert!(refused(&installed).contains("SHA-256"));
    fs::write(&folder.file, NOT_A_LIBRARY).unwrap();
    assert!(
        refused(&installed).contains("SHA-256"),
        "the first answer is kept"
    );
}

/// The real C# library, loaded and outlining; how long the first load took.
#[test]
fn the_built_csharp_library_loads_and_outlines() {
    let Some(built) = std::env::var_os(LIBRARY_ENV) else {
        eprintln!("skipped: set {LIBRARY_ENV} to a library scripts/build-grammars.sh built");
        return;
    };
    let folder = Folder::with(&fs::read(built).unwrap());
    let installed = Arc::new(Installed::new(Manifest::builtin(), PLATFORM, folder.user()));
    let started = Instant::now();
    let grammar = installed.load("csharp").expect("the built library loads");
    eprintln!("first load (hash + dlopen): {:?}", started.elapsed());
    assert!(
        (tree_sitter::MIN_COMPATIBLE_LANGUAGE_VERSION..=tree_sitter::LANGUAGE_VERSION)
            .contains(&grammar.abi_version())
    );
    let started = Instant::now();
    installed.load("csharp").unwrap();
    eprintln!("second load (kept): {:?}", started.elapsed());
    let outliner = Loaded::new(CSharp, installed);
    assert!(outliner.supports("Cart.cs"));
    let symbols = outliner
        .outline("namespace Shop;\npublic class Cart { public int Total() => 0; }\n")
        .unwrap();
    assert_eq!(symbols[0].name, "Shop");
    assert_eq!(symbols[0].children[0].name, "Cart");
    assert_eq!(symbols[0].children[0].children[0].name, "Total");
}
