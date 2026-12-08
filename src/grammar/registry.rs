//! The grammars of one process: each loaded the first time a file of its
//! language is outlined, then kept, whether it loaded or was refused.

use super::manifest::{Entry, Manifest, PLATFORM};
use super::store::Dirs;
use super::{Grammars, Unavailable, Why, load, trust};
use std::sync::OnceLock;
use tree_sitter::Language;

pub struct Installed {
    manifest: Manifest,
    platform: Option<&'static str>,
    /// Found from the environment only when a grammar is first loaded.
    dirs: OnceLock<Dirs>,
    /// One per manifest entry, in its order.
    loaded: Vec<OnceLock<Result<Language, Why>>>,
}

impl Installed {
    /// The compiled-in manifest for this platform, in the folders the
    /// environment names.
    pub fn standard() -> Installed {
        Installed::with(Manifest::builtin(), PLATFORM, OnceLock::new())
    }

    /// For a test: its own manifest, platform and folders.
    pub fn new(manifest: Manifest, platform: Option<&'static str>, dirs: Dirs) -> Installed {
        Installed::with(manifest, platform, OnceLock::from(dirs))
    }

    fn with(manifest: Manifest, platform: Option<&'static str>, dirs: OnceLock<Dirs>) -> Self {
        let loaded = manifest.grammars.iter().map(|_| OnceLock::new()).collect();
        Installed {
            manifest,
            platform,
            dirs,
            loaded,
        }
    }

    fn dirs(&self) -> &Dirs {
        self.dirs.get_or_init(Dirs::from_env)
    }

    /// Nothing is read before the platform is known to have a build.
    fn resolve(&self, entry: &Entry) -> Result<Language, Why> {
        let (_, sum) = entry.build(self.platform).ok_or(Why::NotForPlatform)?;
        let place = self.dirs().locate(entry).ok_or(Why::NotInstalled)?;
        let path = place.path();
        let refused = |why: String| Why::Refused(format!("{}: {why}", path.display()));
        trust::vet(path, sum).map_err(refused)?;
        load::open(path, &entry.symbol).map_err(refused)
    }
}

impl Grammars for Installed {
    fn claims(&self, language: &str, extension: &str) -> bool {
        self.manifest
            .entry(language)
            .is_some_and(|entry| entry.claims(extension))
    }

    fn load(&self, language: &str) -> Result<Language, Unavailable> {
        let Some(index) = self
            .manifest
            .grammars
            .iter()
            .position(|entry| entry.language == language)
        else {
            return Err(Unavailable::unknown(language));
        };
        let entry = &self.manifest.grammars[index];
        self.loaded[index]
            .get_or_init(|| self.resolve(entry))
            .clone()
            .map_err(|why| Unavailable::new(entry, why))
    }
}
