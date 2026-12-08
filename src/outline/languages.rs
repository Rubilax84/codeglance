//! The languages tree-sitter reads here, each one an `Outliner`.

use super::{Outliner, Symbol, extension, syntax};
use tree_sitter::Language;

const TYPESCRIPT_EXTENSIONS: &[&str] = &["ts", "mts", "cts"];
const TSX_EXTENSIONS: &[&str] = &["tsx"];
const JAVASCRIPT_EXTENSIONS: &[&str] = &["js", "mjs", "cjs", "jsx"];

pub struct TypeScript;
pub struct Tsx;
pub struct JavaScript;

impl Outliner for TypeScript {
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn supports(&self, path: &str) -> bool {
        TYPESCRIPT_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn outline(&self, source: &str) -> anyhow::Result<Vec<Symbol>> {
        syntax::symbols(
            &Language::new(tree_sitter_typescript::LANGUAGE_TYPESCRIPT),
            source,
        )
    }
    fn grammar(&self) -> Option<Language> {
        Some(Language::new(tree_sitter_typescript::LANGUAGE_TYPESCRIPT))
    }
}

impl Outliner for Tsx {
    fn language(&self) -> &'static str {
        "tsx"
    }
    fn supports(&self, path: &str) -> bool {
        TSX_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn outline(&self, source: &str) -> anyhow::Result<Vec<Symbol>> {
        syntax::symbols(&Language::new(tree_sitter_typescript::LANGUAGE_TSX), source)
    }
    fn grammar(&self) -> Option<Language> {
        Some(Language::new(tree_sitter_typescript::LANGUAGE_TSX))
    }
}

impl Outliner for JavaScript {
    fn language(&self) -> &'static str {
        "javascript"
    }
    fn supports(&self, path: &str) -> bool {
        JAVASCRIPT_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn outline(&self, source: &str) -> anyhow::Result<Vec<Symbol>> {
        syntax::symbols(&Language::new(tree_sitter_javascript::LANGUAGE), source)
    }
    fn grammar(&self) -> Option<Language> {
        Some(Language::new(tree_sitter_javascript::LANGUAGE))
    }
}
