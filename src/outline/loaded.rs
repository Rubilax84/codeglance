//! An outliner whose grammar is not compiled in but loaded at run time
//! (`grammar`): it reads a file of its language only once the grammar
//! loaded, and asks for it only when such a file comes.

use super::{Outliner, Symbol, extension};
use crate::grammar::{self, Grammars};
use anyhow::Result;
use std::sync::Arc;
use tree_sitter::Language;

/// What a language with a loaded grammar adds: its walk of the tree.
pub trait GrammarOutliner: Send + Sync {
    /// The language's id in `grammars.json`, also `Outline::parsed_as`.
    fn language(&self) -> &'static str;
    fn outline(&self, grammar: &Language, source: &str) -> Result<Vec<Symbol>>;
}

pub struct Loaded<O> {
    outliner: O,
    grammars: Arc<dyn Grammars>,
}

impl<O: GrammarOutliner> Loaded<O> {
    /// With the grammars installed for this process.
    pub fn installed(outliner: O) -> Self {
        Loaded::new(outliner, grammar::installed())
    }

    pub fn new(outliner: O, grammars: Arc<dyn Grammars>) -> Self {
        Loaded { outliner, grammars }
    }

    /// Asked by extension first, so a file of another language never
    /// loads a grammar.
    fn claims(&self, path: &str) -> bool {
        self.grammars
            .claims(self.outliner.language(), &extension(path))
    }
}

impl<O: GrammarOutliner> Outliner for Loaded<O> {
    fn language(&self) -> &'static str {
        self.outliner.language()
    }
    fn supports(&self, path: &str) -> bool {
        self.claims(path) && self.grammar().is_some()
    }
    fn outline(&self, source: &str) -> Result<Vec<Symbol>> {
        let grammar = self
            .grammars
            .load(self.outliner.language())
            .map_err(|unavailable| anyhow::anyhow!("{unavailable}"))?;
        self.outliner.outline(&grammar, source)
    }
    fn grammar(&self) -> Option<Language> {
        self.grammars.load(self.outliner.language()).ok()
    }
    fn missing(&self, path: &str) -> Option<String> {
        if !self.claims(path) {
            return None;
        }
        self.grammars
            .load(self.outliner.language())
            .err()
            .map(|unavailable| unavailable.to_string())
    }
}
