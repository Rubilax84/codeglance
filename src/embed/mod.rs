//! Text to vectors. One implementation today: CodeRankEmbed on Core ML,
//! macOS only; elsewhere the crate builds and search is not offered.

#[cfg(target_os = "macos")]
mod coreml;
pub mod fetch;
mod location;
pub mod shape;

pub use location::{MODEL_ENV, ModelLocation, SETUP, default_dir};

use anyhow::Result;

/// Whether this platform runs the model: Core ML is macOS only, and
/// elsewhere `open` gives no embedder, so search_code is not offered.
pub const RUNS_HERE: bool = cfg!(target_os = "macos");

pub trait Embedder: Send + Sync {
    /// Names the vector space: model and revision. Two embedders with the
    /// same id give the same vectors, so it is part of every cache key.
    fn id(&self) -> &str;
    fn dims(&self) -> usize;
    /// One vector per text, unit length, in order.
    fn embed_code(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>>;
    /// A question about code, embedded the way the model wants questions.
    fn embed_query(&self, query: &str) -> Result<Vec<f32>>;
}

/// The embedder for the model at `location`, when this platform can run
/// it. Nothing is loaded until the first text is embedded.
pub fn open(location: ModelLocation) -> Option<Box<dyn Embedder>> {
    #[cfg(target_os = "macos")]
    {
        Some(Box::new(coreml::CodeRankEmbed::new(location)))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = location;
        None
    }
}
