//! The outline of one known file, from the cache when its blob id is
//! known, parsed only on a miss.

use crate::cache::{CACHE_DIR, OutlineCache};
use crate::hash::blob_sha1;
use crate::outline::{BINARY, LARGE, Outline, Outliners, TEXT};
use crate::repo::{Blob, Repo};
use anyhow::{Result, bail};

/// Source past this is shown by its length only: parsing a generated
/// bundle costs time and its outline helps nobody.
pub const MAX_PARSE_BYTES: usize = 1024 * 1024;
/// How far into a file a NUL byte marks it as binary, as git looks.
const BINARY_SNIFF_BYTES: usize = 8000;

pub struct Outlines {
    cache: Box<dyn OutlineCache>,
    outliners: Outliners,
}

impl Outlines {
    pub fn new(cache: Box<dyn OutlineCache>, outliners: Outliners) -> Self {
        Outlines { cache, outliners }
    }

    pub fn reads(&self, path: &str) -> bool {
        self.outliners.for_path(path).is_some()
    }

    /// Whether `path` is code an outliner reads, where definitions are.
    pub fn defines(&self, path: &str) -> bool {
        self.outliners
            .for_path(path)
            .is_some_and(|outliner| outliner.is_code())
    }

    /// A clean file is looked up by the blob id git already has, without
    /// being read; a changed one is read and hashed.
    pub fn of(&self, repo: &Repo, path: &str) -> Result<Outline> {
        let (sha, bytes) = match repo.blob(path) {
            Some(Blob::Indexed(sha)) => (sha.clone(), None),
            Some(Blob::Changed) => {
                let bytes = repo.read(path)?;
                (blob_sha1(&bytes), Some(bytes))
            }
            None => bail!("`{path}` is not a file git knows here"),
        };
        let language = self.outliners.for_path(path).map_or(TEXT, |o| o.language());
        let trusted = !commits_a_cache(repo);
        if trusted
            && let Some(hit) = self.cache.get(&sha)
            && hit.fits(language)
        {
            return Ok(hit);
        }
        let bytes = match bytes {
            Some(bytes) => bytes,
            None => repo.read(path)?,
        };
        let outline = self.parse(path, &bytes);
        if trusted {
            self.cache.put(&sha, &outline);
        }
        Ok(outline)
    }

    /// The outline of `bytes` as the file `path` would be read, cached nowhere.
    pub fn parse(&self, path: &str, bytes: &[u8]) -> Outline {
        let lines = count_lines(bytes);
        let only_lines = |parsed_as: &str| Outline {
            parsed_as: parsed_as.to_owned(),
            lines,
            symbols: Vec::new(),
        };
        if bytes[..bytes.len().min(BINARY_SNIFF_BYTES)].contains(&0) {
            return Outline {
                lines: 0,
                ..only_lines(BINARY)
            };
        }
        let Some(outliner) = self.outliners.for_path(path) else {
            return only_lines(TEXT);
        };
        if bytes.len() > MAX_PARSE_BYTES {
            return only_lines(LARGE);
        }
        let source = String::from_utf8_lossy(bytes);
        Outline {
            symbols: outliner.outline(&source).unwrap_or_default(),
            ..only_lines(outliner.language())
        }
    }
}

/// The cache folder ignores all it holds, so files git knows there were
/// committed (or the ignore taken away): outlines the repository may have
/// chosen. Such a cache is neither read nor written.
fn commits_a_cache(repo: &Repo) -> bool {
    repo.files_under(CACHE_DIR).next().is_some()
}

pub(crate) fn count_lines(bytes: &[u8]) -> usize {
    let newlines = bytes.iter().filter(|b| **b == b'\n').count();
    match bytes.last() {
        Some(b'\n') | None => newlines,
        Some(_) => newlines + 1,
    }
}
