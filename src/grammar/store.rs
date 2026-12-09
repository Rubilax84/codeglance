//! Where grammar libraries live: the user's folder (`$CODEGLANCE_GRAMMARS`,
//! else `~/.cache/codeglance/grammars`, beside the model), which `grammar
//! add` writes, and a read-only one an install ships beside the binary
//! (`<exe dir>/../share/codeglance/grammars`, for a Homebrew formula).

use super::manifest::Entry;
use super::trust;
use crate::atomic;
use crate::download::{Bounds, download};
use crate::home::home;
use anyhow::{Context, Result, anyhow, bail};
use std::fs;
use std::path::{Path, PathBuf};

pub const GRAMMARS_ENV: &str = "CODEGLANCE_GRAMMARS";
/// Under the home directory, beside the model's `.cache/codeglance/coreml`.
const USER_DIR: &str = ".cache/codeglance/grammars";
/// From the binary's folder.
const SHARED_DIR: &str = "../share/codeglance/grammars";
/// A download waits under this name in the user's folder until checked.
const DOWNLOADING: &str = "download";
/// Everyone reads the folder, only its owner writes it.
#[cfg(unix)]
const DIR_MODE: u32 = 0o755;
/// A grammar's library is a few MB; past these the download is no grammar.
const GRAMMAR_BOUNDS: Bounds = Bounds {
    bytes: 64 * 1024 * 1024,
    seconds: 5 * 60,
};

#[derive(Debug, Clone, Default)]
pub struct Dirs {
    pub user: Option<PathBuf>,
    pub shared: Option<PathBuf>,
}

/// Where an installed library was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    User(PathBuf),
    Shared(PathBuf),
}

impl Place {
    pub fn path(&self) -> &Path {
        match self {
            Place::User(path) | Place::Shared(path) => path,
        }
    }
}

impl Dirs {
    /// From the environment and the binary's own path; reads no folder.
    pub fn from_env() -> Dirs {
        let user = std::env::var_os(GRAMMARS_ENV)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home().map(|home| home.join(USER_DIR)));
        let shared = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|bin| bin.join(SHARED_DIR)));
        Dirs { user, shared }
    }

    /// The library of `entry`, the user's own first; a link counts as
    /// there, for `trust::vet` to refuse.
    pub fn locate(&self, entry: &Entry) -> Option<Place> {
        let name = entry.file_name();
        let there = |dir: &Option<PathBuf>| {
            dir.as_ref()
                .map(|dir| dir.join(&name))
                .filter(|path| fs::symlink_metadata(path).is_ok())
        };
        there(&self.user)
            .map(Place::User)
            .or_else(|| there(&self.shared).map(Place::Shared))
    }

    /// `bytes` placed as `entry`'s library in the user's folder, once they
    /// hash to `sum`; written whole or not at all.
    pub fn install(&self, entry: &Entry, sum: &str, bytes: &[u8]) -> Result<PathBuf> {
        trust::matches(bytes, sum)
            .map_err(|why| anyhow!("{}: {why}; nothing was installed", entry.name))?;
        let dir = self.vetted_user_dir()?;
        let target = dir.join(entry.file_name());
        atomic::write_readable(&target, bytes)
            .with_context(|| format!("cannot write {}", target.display()))?;
        Ok(target)
    }

    /// `install` of a file at hand.
    pub fn install_from(&self, entry: &Entry, sum: &str, file: &Path) -> Result<PathBuf> {
        let bytes = fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
        self.install(entry, sum, &bytes)
    }

    /// `install` of the library downloaded from `url`; the download is
    /// removed whatever happens. The folder is vetted first, so nothing is
    /// written into one a library would be refused from.
    pub fn download(&self, entry: &Entry, url: &str, sum: &str) -> Result<PathBuf> {
        let dir = self.vetted_user_dir()?;
        let staged = dir.join(format!(
            ".{}.{DOWNLOADING}-{}",
            entry.file_name(),
            std::process::id()
        ));
        let installed = download(
            url,
            &staged,
            &format!("download the {} grammar", entry.name),
            GRAMMAR_BOUNDS,
        )
        .and_then(|()| self.install_from(entry, sum, &staged));
        let _ = fs::remove_file(&staged);
        installed
    }

    /// The user's copy of `entry`'s library removed; one an install shipped
    /// is left to that install.
    pub fn remove(&self, entry: &Entry) -> Result<PathBuf> {
        match self.locate(entry) {
            Some(Place::User(path)) => {
                fs::remove_file(&path)
                    .with_context(|| format!("cannot remove {}", path.display()))?;
                Ok(path)
            }
            Some(Place::Shared(path)) => bail!(
                "{} came with codeglance's install, at {}: remove it with that install",
                entry.name,
                path.display()
            ),
            None => bail!("{} is not installed", entry.name),
        }
    }

    /// The user's folder, made when missing, and refused when a library
    /// there would be (`trust::vet_folder`).
    fn vetted_user_dir(&self) -> Result<&Path> {
        let dir = self.created_user_dir()?;
        trust::vet_folder(dir).map_err(|why| anyhow!("{why}: a library there would be refused"))?;
        Ok(dir)
    }

    /// The user's folder, made 0755 (and its parents) when missing: a
    /// umask of 002 would leave it group-writable, and refused.
    fn created_user_dir(&self) -> Result<&Path> {
        let dir = self.user.as_deref().with_context(|| {
            format!("neither {GRAMMARS_ENV} nor an absolute HOME is set: no folder for grammars")
        })?;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, DIR_MODE);
        builder
            .create(dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        Ok(dir)
    }
}
