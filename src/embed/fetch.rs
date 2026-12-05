//! `codeglance model`: the ready Core ML model downloaded once, checked
//! against its pinned checksum before anything is unpacked, and moved into
//! the folder codeglance looks in by default. macOS's own `curl`, `shasum`
//! and `unzip` do the work, so the crate takes no HTTP or zip dependency.

use super::location::ModelLocation;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A zip of the model, its tokenizer and their licence, at a fixed address.
#[derive(Debug, Clone)]
pub struct Package {
    pub url: String,
    pub sha256: String,
}

impl Package {
    /// CodeRankEmbed as `scripts/coreml` converts it, published with the
    /// GitLab project; the checksum pins the exact bytes.
    pub fn coderankembed() -> Package {
        Package {
            url: CODERANKEMBED_URL.to_string(),
            sha256: CODERANKEMBED_SHA256.to_string(),
        }
    }
}

const CODERANKEMBED_URL: &str = "https://gitlab.com/api/v4/projects/dryaglin.andrei%2Fcodeglance/packages/generic/codeglance-model/3c4b608/codeglance-model-coderankembed-3c4b608.zip";
const CODERANKEMBED_SHA256: &str =
    "5ee4436041cd51f720f557428006fa996d03369b309a79d9bad275514227ae41";

/// The download and the unpacked files wait here, beside the target, so the
/// last step is a rename on one file system.
const STAGING: &str = ".download";
const ZIP_FILE: &str = "model.zip";
const UNPACKED: &str = "unpacked";

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The model was already where codeglance finds it: nothing downloaded.
    Present(ModelLocation),
    Installed(ModelLocation),
}

/// The model under `home`'s default folder, downloading `package` only
/// when it is not there yet.
pub fn install(package: &Package, home: &Path) -> Result<Outcome> {
    if let Some(found) = found(home) {
        return Ok(Outcome::Present(found));
    }
    let dir = super::location::default_dir(home);
    let staging = dir.join(STAGING);
    let result = fetch_into(package, &dir, &staging);
    // Whatever happened, no half-download is left behind.
    let _ = fs::remove_dir_all(&staging);
    result?;
    found(home)
        .map(Outcome::Installed)
        .context("the package unpacked, but it holds no model and tokenizer codeglance can use")
}

fn found(home: &Path) -> Option<ModelLocation> {
    ModelLocation::resolve(None, None, None, Some(home.to_path_buf()))
}

fn fetch_into(package: &Package, dir: &Path, staging: &Path) -> Result<()> {
    let _ = fs::remove_dir_all(staging);
    fs::create_dir_all(staging).with_context(|| format!("cannot create {}", staging.display()))?;
    let zip = staging.join(ZIP_FILE);
    run(
        Command::new("curl")
            .args(["--fail", "--location", "--progress-bar", "--output"])
            .arg(&zip)
            .arg(&package.url),
        "download the model",
    )?;
    let sum = sha256(&zip)?;
    if !sum.eq_ignore_ascii_case(&package.sha256) {
        bail!(
            "the download's checksum is {sum}, not {}: nothing was unpacked",
            package.sha256
        );
    }
    let unpacked = staging.join(UNPACKED);
    run(
        Command::new("unzip")
            .arg("-q")
            .arg(&zip)
            .arg("-d")
            .arg(&unpacked),
        "unpack the model",
    )?;
    move_entries(&unpacked, dir)
}

fn sha256(file: &Path) -> Result<String> {
    let output = Command::new("shasum")
        .args(["-a", "256"])
        .arg(file)
        .output()
        .context("cannot run shasum")?;
    if !output.status.success() {
        bail!("shasum failed on {}", file.display());
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .map(str::to_string)
        .context("shasum printed no checksum")
}

/// Each unpacked entry replaces one of the same name in `dir`: a model left
/// without its tokenizer is not found, so it is taken over whole.
fn move_entries(from: &Path, dir: &Path) -> Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target: PathBuf = dir.join(entry.file_name());
        if target.is_dir() {
            fs::remove_dir_all(&target)?;
        } else if target.exists() {
            fs::remove_file(&target)?;
        }
        fs::rename(entry.path(), &target)
            .with_context(|| format!("cannot move the model into {}", target.display()))?;
    }
    Ok(())
}

fn run(command: &mut Command, what: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("cannot {what}: {:?} did not start", command.get_program()))?;
    if !status.success() {
        bail!(
            "cannot {what}: {:?} exited with {status}",
            command.get_program()
        );
    }
    Ok(())
}
