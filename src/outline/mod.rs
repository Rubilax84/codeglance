//! What a source file declares, and where.

mod languages;
mod syntax;

pub use languages::{JavaScript, Tsx, TypeScript};

use serde::{Deserialize, Serialize};

/// `Outline::parsed_as` of a file no outliner reads: only its lines count.
pub const TEXT: &str = "text";
/// `Outline::parsed_as` of a file with NUL bytes: not even lines.
pub const BINARY: &str = "binary";
/// `Outline::parsed_as` of source past `MAX_PARSE_BYTES`: lines only.
pub const LARGE: &str = "large";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SymbolKind {
    Class,
    Interface,
    Type,
    Enum,
    Function,
    Const,
    Method,
    Constructor,
    Getter,
    Setter,
}

impl SymbolKind {
    pub fn label(self) -> &'static str {
        match self {
            SymbolKind::Class => "class",
            SymbolKind::Interface => "interface",
            SymbolKind::Type => "type",
            SymbolKind::Enum => "enum",
            SymbolKind::Function => "function",
            SymbolKind::Const => "const",
            SymbolKind::Method => "method",
            SymbolKind::Constructor => "constructor",
            SymbolKind::Getter => "get",
            SymbolKind::Setter => "set",
        }
    }
}

/// One declaration; lines are 1-based and inclusive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    pub kind: SymbolKind,
    pub name: String,
    pub exported: bool,
    /// The decorators in front of it, such as `@Component`.
    pub decorator: Option<String>,
    pub start_line: usize,
    pub end_line: usize,
    /// The line its name is on, when that is not `start_line`: a decorated
    /// class starts at `@Module(...)`, and the agent may want `class X`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_line: Option<usize>,
    pub children: Vec<Symbol>,
}

/// A file as the tools show it: what read it, its length, its symbols.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outline {
    pub parsed_as: String,
    pub lines: usize,
    pub symbols: Vec<Symbol>,
}

impl Outline {
    /// Whether a cached outline answers for a path read as `language`:
    /// the same blob can sit under two extensions.
    pub fn fits(&self, language: &str) -> bool {
        self.parsed_as == language || self.parsed_as == BINARY || self.parsed_as == LARGE
    }
}

/// One language: a new one is one more implementation in `Outliners`.
pub trait Outliner: Send + Sync {
    /// The name recorded in `Outline::parsed_as`.
    fn language(&self) -> &'static str;
    fn supports(&self, path: &str) -> bool;
    /// The symbols of `source`; a file with syntax errors gives what parsed.
    fn outline(&self, source: &str) -> anyhow::Result<Vec<Symbol>>;
}

pub struct Outliners(Vec<Box<dyn Outliner>>);

impl Outliners {
    pub fn new(list: Vec<Box<dyn Outliner>>) -> Self {
        Outliners(list)
    }

    /// Every language codeglance reads.
    pub fn standard() -> Self {
        Outliners::new(vec![
            Box::new(TypeScript),
            Box::new(Tsx),
            Box::new(JavaScript),
        ])
    }

    pub fn for_path(&self, path: &str) -> Option<&dyn Outliner> {
        self.0
            .iter()
            .find(|outliner| outliner.supports(path))
            .map(Box::as_ref)
    }
}

/// The extension of `path`, lowercased, without the dot.
pub(crate) fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}
