//! The vectors of one known file: from the cache by its blob id, or cut
//! into chunks and embedded now.

use crate::chunk::{self, CHUNKER_VERSION, Chunk};
use crate::embed::Embedder;
use crate::hash::blob_sha1;
use crate::outlines::{Outlines, commits_a_cache};
use crate::repo::{Blob, Repo};
use crate::vectors::{FileVectors, VectorCache};
use anyhow::{Context, Result};
use std::sync::Arc;

pub struct Index {
    outlines: Outlines,
    cache: Arc<dyn VectorCache>,
    embedder: Arc<dyn Embedder>,
    space: String,
}

impl Index {
    pub fn new(
        outlines: Outlines,
        cache: Arc<dyn VectorCache>,
        embedder: Arc<dyn Embedder>,
    ) -> Index {
        let space = format!("{}.chunks{CHUNKER_VERSION}", embedder.id());
        Index {
            outlines,
            cache,
            embedder,
            space,
        }
    }

    /// The model and the chunker the vectors were made with: a change of
    /// either is another space, so its old vectors are never mixed in.
    pub fn space(&self) -> &str {
        &self.space
    }

    /// Whether `path` is source an outliner reads: only that is embedded.
    pub fn reads(&self, path: &str) -> bool {
        self.outlines.reads(path)
    }

    /// The cached vectors of `path`; a changed file is read to hash it.
    /// A cache the repository commits holds none.
    pub fn cached(&self, repo: &Repo, path: &str) -> Result<Option<FileVectors>> {
        if commits_a_cache(repo) {
            return Ok(None);
        }
        let hit = self.cache.get(&self.space, &repo.blob_id(path)?);
        Ok(hit.filter(|vectors| vectors.dims() == self.embedder.dims()))
    }

    /// Embeds every chunk of `path` and keeps them under the id of the
    /// bytes that were read, unless the repository commits the cache.
    pub fn build(&self, repo: &Repo, path: &str) -> Result<FileVectors> {
        let (sha, chunks) = chunks_of(&self.outlines, repo, path)?;
        let texts: Vec<&str> = chunks.iter().map(|chunk| chunk.text.as_str()).collect();
        let vectors = match texts.is_empty() {
            true => Vec::new(),
            false => self
                .embedder
                .embed_code(&texts)
                .with_context(|| format!("embedding `{path}`"))?,
        };
        let spans = chunks.into_iter().map(|chunk| chunk.span).collect();
        let file = FileVectors::new(self.embedder.dims(), spans, &vectors)
            .context("the embedder returned vectors that do not fit the chunks")?;
        if !commits_a_cache(repo) {
            self.cache.put(&self.space, &sha, &file);
        }
        Ok(file)
    }

    /// Embeds code in this index's space without keeping it anywhere.
    pub fn embed_code(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        self.embedder.embed_code(texts)
    }

    pub fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        self.embedder.embed_query(query)
    }
}

/// The chunks of a known file and the blob id of the bytes they were cut
/// from, so a file edited meanwhile is not mislabelled.
pub(crate) fn chunks_of(
    outlines: &Outlines,
    repo: &Repo,
    path: &str,
) -> Result<(String, Vec<Chunk>)> {
    let bytes = repo.read(path)?;
    let sha = match repo.blob(path) {
        Some(Blob::Indexed(sha)) => sha.clone(),
        _ => blob_sha1(&bytes),
    };
    let outline = outlines.of(repo, path)?;
    Ok((
        sha,
        chunk::chunks(path, &outline, &String::from_utf8_lossy(&bytes)),
    ))
}
