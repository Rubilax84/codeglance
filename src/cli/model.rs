//! The embedding model: downloaded into its folder, and opened for the
//! commands that search by meaning.

use anyhow::{Context, Result};
use codeglance::embed::{self, Embedder, ModelLocation};
use std::path::PathBuf;
use std::sync::Arc;

/// The embedding model, when it is set up and this platform runs it; a
/// model whose description is broken is left out, and said so on stderr.
pub fn embedder(model: &Option<PathBuf>, tokenizer: &Option<PathBuf>) -> Option<Arc<dyn Embedder>> {
    let location = ModelLocation::find(model.clone(), tokenizer.clone())?;
    match embed::open(location) {
        Ok(embedder) => embedder.map(Arc::from),
        Err(error) => {
            eprintln!("codeglance: {error:#}");
            None
        }
    }
}

/// The model in the default folder, downloaded when it is not there yet.
pub fn install() -> Result<()> {
    if !embed::RUNS_HERE {
        anyhow::bail!("semantic search runs the model on Core ML, which is macOS only");
    }
    // The model goes under the home directory, in the folder it is looked for.
    let home = codeglance::home::home()
        .context("HOME is not an absolute path: no folder to put the model in")?;
    let outcome = embed::fetch::install(&embed::fetch::Package::coderankembed(), &home)?;
    let (said, location) = match outcome {
        embed::fetch::Outcome::Present(location) => ("already there", location),
        embed::fetch::Outcome::Installed(location) => ("installed", location),
    };
    println!("model {said}: {}", location.model.display());
    Ok(())
}
