//! CodeRankEmbed on Core ML: the tokenizer from `tokenizer.json`, one
//! fixed-length function of the model per input length, run on the CPU and
//! the Neural Engine. Loaded on the first text, then kept.

mod ffi;

use super::shape::{self, LENGTHS};
use super::{Embedder, ModelLocation};
use anyhow::{Context, Result, anyhow};
use std::sync::Mutex;
use tokenizers::{Tokenizer, TruncationParams};

/// The model and its pinned revision.
const ID: &str = "coderankembed-3c4b608";
const DIMS: usize = 768;
/// How this model was trained to see a question; code is embedded as is.
const QUERY_PREFIX: &str = "Represent this query for searching relevant code: ";
/// The model's functions are `tokens_128`, `tokens_256`, `tokens_512`.
const FUNCTION_PREFIX: &str = "tokens_";

pub struct CodeRankEmbed {
    location: ModelLocation,
    /// The mutex also keeps Core ML to one prediction at a time.
    loaded: Mutex<Option<Loaded>>,
}

struct Loaded {
    tokenizer: Tokenizer,
    /// `functions[i]` takes `LENGTHS[i]` tokens.
    functions: Vec<ffi::Function>,
}

impl CodeRankEmbed {
    pub fn new(location: ModelLocation) -> CodeRankEmbed {
        CodeRankEmbed {
            location,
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
        texts.iter().map(|text| loaded.embed(text)).collect()
    }
}

impl Embedder for CodeRankEmbed {
    fn id(&self) -> &str {
        ID
    }

    fn dims(&self) -> usize {
        DIMS
    }

    fn embed_code(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        self.embed(texts)
    }

    fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        let text = format!("{QUERY_PREFIX}{query}");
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
        let compiled = ffi::compiled(&location.model)?;
        let functions = LENGTHS
            .iter()
            .map(|length| ffi::Function::load(&compiled, &format!("{FUNCTION_PREFIX}{length}")))
            .collect::<Result<_>>()?;
        Ok(Loaded {
            tokenizer,
            functions,
        })
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>> {
        let encoding = self
            .tokenizer
            .encode(text, true)
            .map_err(|error| anyhow!("tokenizing: {error}"))?;
        let padded = shape::pad(encoding.get_ids(), &LENGTHS);
        let function = LENGTHS
            .iter()
            .position(|&length| length == padded.length)
            .and_then(|index| self.functions.get(index))
            .context("no model function for this length")?;
        function.predict(&padded.input_ids, &padded.attention_mask, DIMS)
    }
}
