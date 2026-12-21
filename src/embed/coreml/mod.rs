//! A model on Core ML, as its description says (CodeRankEmbed unless told
//! otherwise): the tokenizer from `tokenizer.json`, one
//! fixed-length function of the model per input length, run on the CPU and
//! the Neural Engine. The tokenizer is loaded on the first text, each
//! function on the first text of its length, then kept: a search's question
//! needs only the shortest, and each one loaded costs a Neural Engine load.
//! Processes load in turns: Core ML prepares a model for a program it has
//! not run before (a new codeglance), and two that ask for it at once both
//! fail with an error about `functionName`.

mod ffi;

use super::shape::{self, LENGTHS};
use super::{Description, Embedder, ModelLocation};
use crate::turn::Turn;
use anyhow::{Context, Result, anyhow};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tokenizers::{Tokenizer, TruncationParams};

/// The model's functions are `tokens_128`, `tokens_256`, `tokens_512`.
const FUNCTION_PREFIX: &str = "tokens_";
/// Beside the model: who holds it is the one compiling or loading.
const LOCK_EXTENSION: &str = "lock";
/// How long a load waits for the others. A first load takes seconds; past
/// this, or where the lock file cannot be made, it is tried all the same.
const TURN_WAIT: Duration = Duration::from_secs(60);

pub struct CoreMl {
    location: ModelLocation,
    description: Description,
    /// The mutex also keeps Core ML to one prediction at a time.
    loaded: Mutex<Option<Loaded>>,
}

struct Loaded {
    tokenizer: Tokenizer,
    compiled: PathBuf,
    /// The file that gives this process its turn to load.
    lock: PathBuf,
    /// `functions[i]` takes `LENGTHS[i]` tokens.
    functions: PerLength<ffi::Function>,
}

/// One thing for each input length, made the first time it is asked for;
/// one that failed is made again the next time.
struct PerLength<T> {
    made: Vec<Option<T>>,
}

impl<T> PerLength<T> {
    fn new(lengths: usize) -> PerLength<T> {
        PerLength {
            made: (0..lengths).map(|_| None).collect(),
        }
    }

    fn get(&mut self, index: usize, make: impl FnOnce() -> Result<T>) -> Result<&T> {
        let slot = self
            .made
            .get_mut(index)
            .context("no model function for this length")?;
        if slot.is_none() {
            *slot = Some(make()?);
        }
        slot.as_ref().context("no model function for this length")
    }
}

impl CoreMl {
    pub fn new(location: ModelLocation, description: Description) -> CoreMl {
        CoreMl {
            location,
            description,
            loaded: Mutex::new(None),
        }
    }

    /// A failed load is tried again on the next call, never cached.
    fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        let mut guard = self
            .loaded
            .lock()
            .map_err(|_| anyhow!("an earlier embedding panicked"))?;
        let loaded = match guard.as_mut() {
            Some(loaded) => loaded,
            None => guard.insert(Loaded::open(&self.location)?),
        };
        let dims = self.description.dims;
        texts.iter().map(|text| loaded.embed(text, dims)).collect()
    }
}

impl Embedder for CoreMl {
    fn id(&self) -> &str {
        &self.description.id
    }

    fn dims(&self) -> usize {
        self.description.dims
    }

    fn embed_code(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        self.embed(texts)
    }

    fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        let text = format!("{}{query}", self.description.query_prefix);
        self.embed(&[&text])?
            .pop()
            .context("the model returned no vector")
    }
}

impl Loaded {
    fn open(location: &ModelLocation) -> Result<Loaded> {
        let mut tokenizer = Tokenizer::from_file(&location.tokenizer)
            .map_err(|error| anyhow!("loading `{}`: {error}", location.tokenizer.display()))?;
        let longest = LENGTHS[LENGTHS.len() - 1];
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: longest,
                ..TruncationParams::default()
            }))
            .map_err(|error| anyhow!("tokenizer truncation: {error}"))?;
        tokenizer.with_padding(None);
        let lock = location.model.with_extension(LOCK_EXTENSION);
        let compiled = in_turn(&lock, || ffi::compiled(&location.model))?;
        Ok(Loaded {
            tokenizer,
            compiled,
            lock,
            functions: PerLength::new(LENGTHS.len()),
        })
    }

    fn embed(&mut self, text: &str, dims: usize) -> Result<Vec<f32>> {
        let encoding = self
            .tokenizer
            .encode(text, true)
            .map_err(|error| anyhow!("tokenizing: {error}"))?;
        let padded = shape::pad(encoding.get_ids(), &LENGTHS);
        let index = LENGTHS
            .iter()
            .position(|&length| length == padded.length)
            .context("no model function for this length")?;
        let (compiled, lock) = (&self.compiled, &self.lock);
        let function = self.functions.get(index, || {
            let name = format!("{FUNCTION_PREFIX}{}", LENGTHS[index]);
            in_turn(lock, || ffi::Function::load(compiled, &name))
        })?;
        function.predict(&padded.input_ids, &padded.attention_mask, dims)
    }
}

/// `work` while no other process does work of the same `lock`.
fn in_turn<T>(lock: &Path, work: impl FnOnce() -> T) -> T {
    let _turn = Turn::take(lock, TURN_WAIT);
    work()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn the_space_and_length_come_from_the_description_without_loading() {
        let location = ModelLocation {
            model: "/nowhere/m.mlpackage".into(),
            tokenizer: "/nowhere/tokenizer.json".into(),
        };
        let description = Description {
            id: "qwen3-x".into(),
            dims: 1024,
            query_prefix: String::new(),
        };
        let embedder = CoreMl::new(location, description);
        assert_eq!((embedder.id(), embedder.dims()), ("qwen3-x", 1024));
    }

    #[test]
    fn a_length_is_made_on_its_first_text_and_kept() {
        let made = Cell::new(0);
        let mut per_length = PerLength::new(3);
        let make = |value: u32| {
            made.set(made.get() + 1);
            Ok(value)
        };
        assert_eq!(*per_length.get(0, || make(128)).unwrap(), 128);
        assert_eq!(*per_length.get(0, || make(999)).unwrap(), 128);
        assert_eq!(made.get(), 1, "the shortest only, once");
        assert_eq!(*per_length.get(2, || make(512)).unwrap(), 512);
        assert_eq!(made.get(), 2, "the longest when it comes, the middle never");
        assert!(per_length.get(3, || make(1)).is_err());
        assert_eq!(made.get(), 2, "past the lengths nothing is made");
    }

    #[test]
    fn work_waits_for_its_turn_and_is_done_where_no_lock_can_be_made() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("m.lock");
        let free = |file: &Path| Turn::take(file, Duration::from_millis(20)).is_some();
        assert!(!in_turn(&lock, || free(&lock)), "held while it works");
        assert!(Turn::take(&lock, TURN_WAIT).is_some(), "given back");
        assert_eq!(in_turn(&dir.path().join("none/m.lock"), || 7), 7);
    }

    #[test]
    fn a_length_that_failed_is_made_again() {
        let mut per_length = PerLength::new(1);
        assert!(per_length.get(0, || Err(anyhow!("busy"))).is_err());
        assert_eq!(*per_length.get(0, || Ok(7)).unwrap(), 7);
    }
}
