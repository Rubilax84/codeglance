//! Text to vectors. One implementation today: a model on Core ML
//! (CodeRankEmbed, or another its description names), macOS only;
//! elsewhere the crate builds and search is not offered.

#[cfg(target_os = "macos")]
mod coreml;
mod description;
pub mod fetch;
mod location;
pub mod shape;

pub use description::Description;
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
/// it; an error when its description is broken. Nothing is loaded until
/// the first text is embedded.
pub fn open(location: ModelLocation) -> Result<Option<Box<dyn Embedder>>> {
    #[cfg(target_os = "macos")]
    {
        let description = Description::of(&location.model)?;
        Ok(Some(Box::new(coreml::CoreMl::new(location, description))))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = location;
        Ok(None)
    }
}
