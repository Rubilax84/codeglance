//! The embedding model: downloaded into its folder, and opened for the
//! commands that search by meaning.

use anyhow::{Context, Result};
use codeglance::embed::{self, Embedder, ModelLocation};
use std::path::PathBuf;
use std::sync::Arc;

/// The model goes under the home directory, in the folder it is looked for.
const HOME_ENV: &str = "HOME";

/// The embedding model, when it is set up and this platform runs it.
pub fn embedder(model: &Option<PathBuf>, tokenizer: &Option<PathBuf>) -> Option<Arc<dyn Embedder>> {
    ModelLocation::find(model.clone(), tokenizer.clone())
        .and_then(embed::open)
        .map(Arc::from)
}

/// The model in the default folder, downloaded when it is not there yet.
pub fn install() -> Result<()> {
    if !cfg!(target_os = "macos") {
        anyhow::bail!("semantic search runs the model on Core ML, which is macOS only");
    }
    let home =
        std::env::var_os(HOME_ENV).context("HOME is not set: no folder to put the model in")?;
    let outcome = embed::fetch::install(&embed::fetch::Package::coderankembed(), home.as_ref())?;
    let (said, location) = match outcome {
        embed::fetch::Outcome::Present(location) => ("already there", location),
        embed::fetch::Outcome::Installed(location) => ("installed", location),
    };
    println!("model {said}: {}", location.model.display());
    Ok(())
}
