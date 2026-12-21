//! The vectors of one known file: from the cache by its blob id, or cut
//! into chunks and embedded now.

use crate::chunk::{self, CHUNKER_VERSION, Chunk};
use crate::embed::Embedder;
use crate::hash::{blob_sha1, sha256, verified};
use crate::outlines::Outlines;
use crate::repo::{Blob, Repo, read_unless_large};
use crate::shown::echoed;
use crate::vectors::{FileVectors, VectorCache};
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Index {
    pub(crate) outlines: Outlines,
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
    pub fn cached(&self, repo: &Repo, path: &str) -> Result<Option<FileVectors>> {
        let hit = self.cache.get(&self.space, &repo.blob_id(path)?);
        Ok(hit.filter(|vectors| vectors.dims() == self.embedder.dims()))
    }

    /// Reuse exact embedding inputs, but always take spans from today's source.
    pub fn build(&self, repo: &Repo, path: &str) -> Result<FileVectors> {
        self.build_counted(repo, path).map(|(file, _)| file)
    }

    pub(crate) fn build_counted(&self, repo: &Repo, path: &str) -> Result<(FileVectors, usize)> {
        let (sha, chunks) = chunks_of(&self.outlines, repo, path)?;
        let hashes: Vec<_> = if sha.is_some() && chunks.len() > 1 {
            chunks.iter().map(|c| sha256(c.text.as_bytes())).collect()
        } else {
            Vec::new()
        };
        let (vectors, reused) = self
            .embed_changed(path, &chunks, &hashes)
            .with_context(|| format!("embedding `{path}`"))?;
        let spans = chunks.into_iter().map(|chunk| chunk.span).collect();
        let file = FileVectors::new(self.embedder.dims(), spans, &vectors)
            .context("the embedder returned vectors that do not fit the chunks")?;
        if let Some(sha) = sha {
            self.cache.put(&self.space, &sha, &file);
            if !hashes.is_empty() {
                self.cache.remember(&self.space, path, &sha, &hashes);
            }
        }
        Ok((file, reused))
    }

    fn embed_changed(
        &self,
        path: &str,
        chunks: &[Chunk],
        hashes: &[String],
    ) -> Result<(Vec<Vec<f32>>, usize)> {
        let mut rows = vec![Vec::new(); chunks.len()];
        if !hashes.is_empty()
            && let Some((old, keys)) = self.cache.previous(&self.space, path)
            && old.dims() == self.embedder.dims()
        {
            let positions: HashMap<_, _> = keys
                .into_iter()
                .enumerate()
                .map(|(i, key)| (key, i))
                .collect();
            for (row, key) in rows.iter_mut().zip(hashes) {
                if let Some(&i) = positions.get(key)
                    && let Some(vector) = old.vector(i)
                {
                    *row = vector;
                }
            }
        }
        let missing: Vec<_> = chunks
            .iter()
            .zip(&rows)
            .filter(|(_, row)| row.is_empty())
            .map(|(chunk, _)| chunk.text.as_str())
            .collect();
        if !missing.is_empty() {
            let fresh = self.embedder.embed_code(&missing)?;
            if fresh.len() != missing.len() {
                bail!("the embedder returned vectors that do not fit the chunks");
            }
            for (row, vector) in rows.iter_mut().filter(|v| v.is_empty()).zip(fresh) {
                *row = vector;
            }
        }
        Ok((rows, chunks.len() - missing.len()))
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
/// from, so a file edited meanwhile is not mislabelled; no id when the
/// index names the file by another blob's (`hash::verified`), so nothing
/// cut from it is kept. A file past `MAX_PARSE_BYTES` is not read, nor is
/// one that cannot be read: it has no chunks, and nothing is kept for it.
/// A path git does not list is an error.
pub(crate) fn chunks_of(
    outlines: &Outlines,
    repo: &Repo,
    path: &str,
) -> Result<(Option<String>, Vec<Chunk>)> {
    let Some(blob) = repo.blob(path) else {
        bail!("`{}` is not a file git knows here", echoed(path));
    };
    let Ok(Some(bytes)) = read_unless_large(repo, path) else {
        return Ok((None, Vec::new()));
    };
    let sha = match blob {
        Blob::Indexed(sha) => verified(sha, &bytes).map(str::to_owned),
        Blob::Changed => Some(blob_sha1(&bytes)),
    };
    let outline = outlines.of(repo, path)?;
    Ok((
        sha,
        chunk::chunks(path, &outline, &String::from_utf8_lossy(&bytes)),
    ))
}
