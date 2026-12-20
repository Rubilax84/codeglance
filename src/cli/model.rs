//! The embedding model: downloaded into its folder, and opened for the
//! commands that search by meaning.

use anyhow::{Context, Result};
use codeglance::embed::{self, Embedder, ModelLocation, SETUP};
use std::path::PathBuf;
use std::sync::Arc;

/// The embedding model, when it is set up and this platform runs it; a
/// model whose description is broken is left out, and said so on stderr.
/// For `serve`, which runs without semantic search when there is no model.
pub fn embedder(model: &Option<PathBuf>, tokenizer: &Option<PathBuf>) -> Option<Arc<dyn Embedder>> {
    open(model, tokenizer).unwrap_or_else(|error| {
        eprintln!("codeglance: {error:#}");
        None
    })
}

/// The embedding model for a command that cannot run without it: a missing
/// model is answered with how to set one up, a broken one with what is wrong
/// with it (the setup hint would only mislead there).
pub fn required(model: &Option<PathBuf>, tokenizer: &Option<PathBuf>) -> Result<Arc<dyn Embedder>> {
    open(model, tokenizer)?.context(SETUP)
}

fn open(model: &Option<PathBuf>, tokenizer: &Option<PathBuf>) -> Result<Option<Arc<dyn Embedder>>> {
    let Some(location) = ModelLocation::find(model.clone(), tokenizer.clone()) else {
        return Ok(None);
    };
    Ok(embed::open(location)?.map(Arc::from))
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

/// Same availability decision for MCP startup and the optional doctor probe.
pub fn server_search(
    root: &codeglance::repo::Root,
    model: Option<Arc<dyn Embedder>>,
) -> Option<codeglance::search::Search> {
    model.map(|model| codeglance::search::Search::standard(root, model))
}
