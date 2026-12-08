//! The outline of one known file, from the cache when its blob id is
//! known, parsed only on a miss.

use crate::cache::{CACHE_DIR, OutlineCache};
use crate::hash::blob_sha1;
use crate::outline::{BINARY, LARGE, Outline, Outliners, TEXT, shown_symbols};
use crate::repo::{Blob, Repo};
use anyhow::{Result, bail};
use std::num::NonZeroUsize;
use std::panic::resume_unwind;
use std::thread;

/// Source past this is shown by its length only: parsing a generated
/// bundle costs time and its outline helps nobody.
pub const MAX_PARSE_BYTES: usize = 1024 * 1024;
/// How far into a file a NUL byte marks it as binary, as git looks.
const BINARY_SNIFF_BYTES: usize = 8000;
/// The most threads outlines are read on: past it the disk, not the
/// parsing, is the wait.
const MAX_READERS: usize = 8;
/// Fewer files than this a thread are read on the calling one alone.
const FILES_PER_READER: usize = 64;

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

    /// Why `path` is not outlined when an outliner would read it: its
    /// language's grammar is not installed, say.
    pub fn missing(&self, path: &str) -> Option<String> {
        self.outliners.missing(path)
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
        self.of_trusting(repo, path, !commits_a_cache(repo))
    }

    /// `of`, the cache read and written only when it is `trusted`.
    fn of_trusting(&self, repo: &Repo, path: &str, trusted: bool) -> Result<Outline> {
        let (sha, bytes) = match repo.blob(path) {
            Some(Blob::Indexed(sha)) => (sha.clone(), None),
            Some(Blob::Changed) => {
                let bytes = repo.read(path)?;
                (blob_sha1(&bytes), Some(bytes))
            }
            None => bail!("`{path}` is not a file git knows here"),
        };
        let language = self.outliners.for_path(path).map_or(TEXT, |o| o.language());
        if trusted
            && let Some(hit) = self.cache.get(&sha)
            && hit.fits(language)
            && hit.is_sound()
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

    /// What `answer` makes of the outline of each of `paths`, in their
    /// order, the outlines read side by side: a find over a large repository
    /// reads thousands of cache entries. Only the answers are kept.
    pub fn each<R: Send>(
        &self,
        repo: &Repo,
        paths: &[String],
        answer: impl Fn(&str, Outline) -> R + Sync,
    ) -> Result<Vec<R>> {
        let readers = thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .min(MAX_READERS)
            .min(paths.len().div_ceil(FILES_PER_READER))
            .max(1);
        let trusted = !commits_a_cache(repo);
        let read = |part: &[String]| -> Result<Vec<R>> {
            part.iter()
                .map(|path| Ok(answer(path, self.of_trusting(repo, path, trusted)?)))
                .collect()
        };
        if readers == 1 {
            return read(paths);
        }
        let part = paths.len().div_ceil(readers);
        thread::scope(|scope| {
            let running: Vec<_> = paths
                .chunks(part)
                .map(|part| scope.spawn(move || read(part)))
                .collect();
            let mut answers = Vec::with_capacity(paths.len());
            for reader in running {
                answers.extend(reader.join().unwrap_or_else(|panic| resume_unwind(panic))?);
            }
            Ok(answers)
        })
    }

    /// The outline of `bytes` as the file `path` would be read, cached nowhere.
    pub fn parse(&self, path: &str, bytes: &[u8]) -> Outline {
        parse(&self.outliners, path, bytes)
    }
}

/// The outline of `bytes` as `outliners` read the file `path`.
pub(crate) fn parse(outliners: &Outliners, path: &str, bytes: &[u8]) -> Outline {
    let lines = count_lines(bytes);
    let only_lines = |parsed_as: &str| Outline {
        parsed_as: parsed_as.to_owned(),
        lines,
        symbols: Vec::new(),
    };
    if is_binary(bytes) {
        return Outline {
            lines: 0,
            ..only_lines(BINARY)
        };
    }
    let Some(outliner) = outliners.for_path(path) else {
        return only_lines(TEXT);
    };
    if bytes.len() > MAX_PARSE_BYTES {
        return only_lines(LARGE);
    }
    let source = String::from_utf8_lossy(bytes);
    Outline {
        symbols: shown_symbols(outliner.outline(&source).unwrap_or_default()),
        ..only_lines(outliner.language())
    }
}

/// The cache folder ignores all it holds, so files git knows there were
/// committed (or the ignore taken away): outlines, vectors and counts the
/// repository may have chosen. Such a cache is neither read nor written,
/// however the repository spells the folder the disk takes for it.
pub fn commits_a_cache(repo: &Repo) -> bool {
    repo.tracks_on_disk(CACHE_DIR)
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_SNIFF_BYTES)].contains(&0)
}

pub(crate) fn count_lines(bytes: &[u8]) -> usize {
    let newlines = bytes.iter().filter(|b| **b == b'\n').count();
    match bytes.last() {
        Some(b'\n') | None => newlines,
        Some(_) => newlines + 1,
    }
}
