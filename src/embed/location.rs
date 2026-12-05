//! Where the model and its tokenizer are: an explicit path, the
//! environment, or the place `scripts/coreml` puts them.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const MODEL_ENV: &str = "CODEGLANCE_MODEL";
const HOME_ENV: &str = "HOME";
const TOKENIZER_FILE: &str = "tokenizer.json";
/// Under the home directory, where `scripts/coreml/README.md` writes them.
const DEFAULT_MODEL: &str = ".cache/codeglance/coreml/CodeRankEmbed-3c4b608.mlpackage";
const DEFAULT_TOKENIZER: &str = ".cache/codeglance/models/CodeRankEmbed-3c4b608/tokenizer.json";
pub const SETUP: &str = "semantic search needs the CodeRankEmbed Core ML model (macOS): \
download it as the README's Semantic search section says (one command, into \
~/.cache/codeglance/coreml), or make it with scripts/coreml/README.md and pass --model \
<path to .mlpackage> or set CODEGLANCE_MODEL (tokenizer.json beside it, or --tokenizer)";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelLocation {
    pub model: PathBuf,
    pub tokenizer: PathBuf,
}

impl ModelLocation {
    /// From the arguments, then `CODEGLANCE_MODEL`, then the defaults under
    /// the home directory; `None` when the model or tokenizer is missing.
    pub fn find(model: Option<PathBuf>, tokenizer: Option<PathBuf>) -> Option<ModelLocation> {
        let env = std::env::var_os(MODEL_ENV).filter(|value| !value.is_empty());
        let home = std::env::var_os(HOME_ENV).map(PathBuf::from);
        ModelLocation::resolve(model, tokenizer, env, home)
    }

    /// A model named explicitly never falls back to the default one, and
    /// the tokenizer beside a model wins over the default tokenizer.
    pub fn resolve(
        model: Option<PathBuf>,
        tokenizer: Option<PathBuf>,
        env: Option<OsString>,
        home: Option<PathBuf>,
    ) -> Option<ModelLocation> {
        let model = model
            .or(env.map(PathBuf::from))
            .or_else(|| home.as_ref().map(|home| home.join(DEFAULT_MODEL)))?;
        let tokenizer = tokenizer.or_else(|| {
            let beside = model.parent().map(|dir| dir.join(TOKENIZER_FILE));
            beside
                .filter(|path| path.is_file())
                .or_else(|| home.as_ref().map(|home| home.join(DEFAULT_TOKENIZER)))
        })?;
        (is_package(&model) && tokenizer.is_file()).then_some(ModelLocation { model, tokenizer })
    }
}

/// An `.mlpackage` is a directory.
fn is_package(path: &Path) -> bool {
    path.is_dir()
}
