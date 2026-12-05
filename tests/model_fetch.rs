//! `codeglance model` against a package served from a file: macOS's own
//! curl, shasum, unzip and zip do the work, as they do for the real one.
#![cfg(target_os = "macos")]

use codeglance::embed::default_dir;
use codeglance::embed::fetch::{Outcome, Package, install};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MODEL: &str = "CodeRankEmbed-3c4b608.mlpackage";
const TOKENIZER: &str = "tokenizer.json";
const LICENSE: &str = "LICENSE.txt";
const STAGING: &str = ".download";

struct Served {
    _dir: tempfile::TempDir,
    home: PathBuf,
    zip: PathBuf,
}

impl Served {
    /// A home with nothing in it, and a zip holding `entries` beside it.
    fn new(entries: &[&str]) -> Served {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let content = dir.path().join("content");
        fs::create_dir_all(&content).unwrap();
        for entry in entries {
            match *entry {
                MODEL => {
                    fs::create_dir_all(content.join(MODEL).join("Data")).unwrap();
                    fs::write(content.join(MODEL).join("Manifest.json"), "{}").unwrap();
                }
                file => fs::write(content.join(file), file).unwrap(),
            }
        }
        let zip = dir.path().join("package.zip");
        if !entries.is_empty() {
            let status = Command::new("zip")
                .arg("-qr")
                .arg(&zip)
                .args(entries)
                .current_dir(&content)
                .status()
                .unwrap();
            assert!(status.success());
        }
        Served {
            _dir: dir,
            home,
            zip,
        }
    }

    fn package(&self) -> Package {
        Package {
            url: format!("file://{}", self.zip.display()),
            sha256: sha256(&self.zip),
        }
    }

    fn models(&self) -> PathBuf {
        default_dir(&self.home)
    }
}

fn sha256(file: &Path) -> String {
    let out = Command::new("shasum")
        .args(["-a", "256"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

fn no_staging_left(served: &Served) {
    assert!(
        !served.models().join(STAGING).exists(),
        "a half-download was left"
    );
}

#[test]
fn the_model_is_downloaded_checked_and_unpacked_where_it_is_looked_for() {
    let served = Served::new(&[MODEL, TOKENIZER, LICENSE]);
    let outcome = install(&served.package(), &served.home).unwrap();
    let Outcome::Installed(location) = outcome else {
        panic!("expected a fresh install, got {outcome:?}");
    };
    assert_eq!(location.model, served.models().join(MODEL));
    assert_eq!(location.tokenizer, served.models().join(TOKENIZER));
    assert!(location.model.join("Manifest.json").is_file());
    assert!(served.models().join(LICENSE).is_file());
    no_staging_left(&served);
}

#[test]
fn a_model_already_in_place_is_not_downloaded_again() {
    let served = Served::new(&[]);
    fs::create_dir_all(served.models().join(MODEL)).unwrap();
    fs::write(served.models().join(TOKENIZER), "t").unwrap();
    let nowhere = Package {
        url: format!("file://{}", served.home.join("missing.zip").display()),
        sha256: "0".repeat(64),
    };
    let outcome = install(&nowhere, &served.home).unwrap();
    assert!(matches!(outcome, Outcome::Present(_)), "{outcome:?}");
    no_staging_left(&served);
}

#[test]
fn a_download_that_fails_leaves_nothing_behind() {
    let served = Served::new(&[]);
    let nowhere = Package {
        url: format!("file://{}", served.home.join("missing.zip").display()),
        sha256: "0".repeat(64),
    };
    let error = install(&nowhere, &served.home).unwrap_err().to_string();
    assert!(error.contains("download"), "{error}");
    no_staging_left(&served);
    assert!(!served.models().join(MODEL).exists());
}

#[test]
fn a_download_with_another_checksum_is_never_unpacked() {
    let served = Served::new(&[MODEL, TOKENIZER]);
    let tampered = Package {
        sha256: "0".repeat(64),
        ..served.package()
    };
    let error = install(&tampered, &served.home).unwrap_err().to_string();
    assert!(error.contains("checksum"), "{error}");
    assert!(!served.models().join(MODEL).exists());
    assert!(!served.models().join(TOKENIZER).exists());
    no_staging_left(&served);
}

#[test]
fn a_checked_file_that_is_no_zip_is_refused_at_unpacking() {
    let served = Served::new(&[]);
    fs::write(&served.zip, "not a zip").unwrap();
    let error = install(&served.package(), &served.home)
        .unwrap_err()
        .to_string();
    assert!(error.contains("unpack"), "{error}");
    no_staging_left(&served);
}

#[test]
fn a_package_without_the_model_is_reported_not_installed() {
    let served = Served::new(&[LICENSE]);
    let error = install(&served.package(), &served.home)
        .unwrap_err()
        .to_string();
    assert!(error.contains("no model"), "{error}");
    no_staging_left(&served);
}

#[test]
fn a_model_left_without_its_tokenizer_is_replaced_whole() {
    let served = Served::new(&[MODEL, TOKENIZER]);
    let stale = served.models().join(MODEL).join("stale");
    fs::create_dir_all(served.models().join(MODEL)).unwrap();
    fs::write(&stale, "old").unwrap();
    let outcome = install(&served.package(), &served.home).unwrap();
    assert!(matches!(outcome, Outcome::Installed(_)), "{outcome:?}");
    assert!(!stale.exists(), "the old model was kept");
    assert!(served.models().join(MODEL).join("Manifest.json").is_file());
}

#[test]
fn the_command_says_where_the_model_is_when_it_is_there() {
    let served = Served::new(&[]);
    fs::create_dir_all(served.models().join(MODEL)).unwrap();
    fs::write(served.models().join(TOKENIZER), "t").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("model")
        .env("HOME", &served.home)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("model already there"), "{stdout}");
    assert!(stdout.contains(MODEL), "{stdout}");
}
