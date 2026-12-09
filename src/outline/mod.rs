//! What a source file declares, and where.

mod csharp;
mod go;
mod java;
mod languages;
mod loaded;
mod markdown;
pub mod members;
mod nodes;
mod parsed;
mod pattern;
mod python;
mod rust;
mod sfc;
mod sound;
mod state;
mod syntax;

pub use csharp::CSharp;
pub use go::Go;
pub use java::Java;
pub use languages::{JavaScript, Tsx, TypeScript};
pub use loaded::{GrammarOutliner, Loaded};
pub use markdown::Markdown;
pub use parsed::Parsed;
pub use python::Python;
pub use rust::Rust;
pub use sfc::Sfc;
pub(crate) use sound::shown_symbols;

use serde::{Deserialize, Serialize};

/// `Outline::parsed_as` of a file no outliner reads: only its lines count.
pub const TEXT: &str = "text";
/// `Outline::parsed_as` of a file with NUL bytes: not even lines.
pub const BINARY: &str = "binary";
/// `Outline::parsed_as` of source past `MAX_PARSE_BYTES`: lines only.
pub const LARGE: &str = "large";
/// `Outline::parsed_as` of a known file that could not be read: replaced by
/// a symlink or a FIFO since git looked, or not readable by this user.
/// Never cached: it says nothing of a blob.
pub const UNREADABLE: &str = "unreadable";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SymbolKind {
    Class,
    Interface,
    Type,
    Enum,
    Function,
    Const,
    /// A JavaScript or TypeScript variable declared with `let`.
    Let,
    /// One declared with `var`.
    Var,
    Method,
    Constructor,
    Getter,
    Setter,
    Struct,
    Trait,
    /// An `impl` block, named by its type: `Cart`, `Display for Cart`.
    Impl,
    /// An inline `mod name { ... }`, or a C# namespace.
    Module,
    Macro,
    Static,
    /// A heading of a document and what is under it.
    Section,
    /// A numbered item of a document that runs over several lines.
    Item,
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
            SymbolKind::Let => "let",
            SymbolKind::Var => "var",
            SymbolKind::Method => "method",
            SymbolKind::Constructor => "constructor",
            SymbolKind::Getter => "get",
            SymbolKind::Setter => "set",
            SymbolKind::Struct => "struct",
            SymbolKind::Trait => "trait",
            SymbolKind::Impl => "impl",
            SymbolKind::Module => "mod",
            SymbolKind::Macro => "macro",
            SymbolKind::Static => "static",
            SymbolKind::Section => "section",
            SymbolKind::Item => "item",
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
    /// The named fields of a struct or a class: the state it keeps, which
    /// a review weighs beside its methods. A class's injected dependencies
    /// are counted apart, in `deps`, never here as well.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub fields: usize,
    /// The dependencies a class has injected: a field set by `inject(...)`,
    /// a constructor parameter typed with a class. Always 0 in Rust.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub deps: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// The attributes that make an item a test, or a module of tests.
const TEST_ATTRIBUTES: &[&str] = &["#[test]", "::test]", "#[cfg(test)]"];

impl Symbol {
    /// A test, by its attributes: `#[test]`, `#[tokio::test]`, or a
    /// `#[cfg(test)]` module. A test file is told by its path instead.
    pub fn is_test(&self) -> bool {
        self.decorator
            .as_deref()
            .is_some_and(|d| TEST_ATTRIBUTES.iter().any(|a| d.contains(a)))
    }
}

/// A file as the tools show it: what read it, its length, its symbols.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outline {
    pub parsed_as: String,
    pub lines: usize,
    pub symbols: Vec<Symbol>,
    /// The file did not parse cleanly: definitions after the error may be
    /// missing from `symbols` (`Parsed::errors`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parse_errors: bool,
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
    /// The symbols of `source`, and whether it had syntax errors: such a
    /// file gives what parsed.
    fn read(&self, source: &str) -> anyhow::Result<Parsed>;
    /// The symbols of `source` alone.
    fn outline(&self, source: &str) -> anyhow::Result<Vec<Symbol>> {
        Ok(self.read(source)?.symbols)
    }
    /// Code defines things; a document has sections, and a heading `Cart`
    /// is no definition of `Cart`, nothing to embed and fine to read whole.
    fn is_code(&self) -> bool {
        true
    }
    /// The tree-sitter grammar it reads with, so the code of a file can be
    /// told from its comments and strings; `None` leaves a name found by
    /// its spelling alone.
    fn grammar(&self) -> Option<tree_sitter::Language> {
        None
    }
    /// Why `path`, a file of this language, is not outlined, as a line for
    /// the answer about it: its grammar is not installed, say.
    fn missing(&self, _path: &str) -> Option<String> {
        None
    }
}

pub struct Outliners(Vec<Box<dyn Outliner>>);

impl Outliners {
    pub fn new(list: Vec<Box<dyn Outliner>>) -> Self {
        Outliners(list)
    }

    /// Every language codeglance outlines: the code and Markdown, and the
    /// languages whose grammar is installed (`grammar`), last, so that no
    /// other file asks for one.
    pub fn standard() -> Self {
        Outliners::new(vec![
            Box::new(TypeScript),
            Box::new(Tsx),
            Box::new(JavaScript),
            Box::new(Rust),
            Box::new(Python),
            Box::new(Go),
            Box::new(Java),
            Box::new(Sfc::vue()),
            Box::new(Sfc::svelte()),
            Box::new(Sfc::astro()),
            Box::new(Markdown),
            Box::new(Loaded::installed(CSharp)),
        ])
    }

    /// The languages of code: what search embeds, `similar` compares and
    /// the read hook guards.
    pub fn code() -> Self {
        let Outliners(all) = Outliners::standard();
        Outliners::new(all.into_iter().filter(|o| o.is_code()).collect())
    }

    /// The grammar of the outliner that reads `path`, when it has one.
    pub fn grammar(&self, path: &str) -> Option<tree_sitter::Language> {
        self.for_path(path).and_then(Outliner::grammar)
    }

    pub fn for_path(&self, path: &str) -> Option<&dyn Outliner> {
        self.0
            .iter()
            .find(|outliner| outliner.supports(path))
            .map(Box::as_ref)
    }

    /// Why `path` is not outlined when an outliner would read it.
    pub fn missing(&self, path: &str) -> Option<String> {
        self.0.iter().find_map(|outliner| outliner.missing(path))
    }
}

/// Extensions of source in languages codeglance does not outline: a
/// definition there is one a grep finds and the tools never will.
const OTHER_CODE: [&str; 29] = [
    "c", "cc", "clj", "cpp", "cs", "cxx", "dart", "erl", "ex", "exs", "fs", "groovy", "h", "hh",
    "hpp", "hs", "kt", "kts", "lua", "m", "ml", "mm", "nim", "php", "pl", "rb", "scala", "swift",
    "zig",
];

/// Languages codeglance does not outline that define only some kinds: SQL
/// creates functions and types, never a class, an interface or a constant,
/// so a repository's migrations do not stop a grep for a class.
const NARROW_OTHER_CODE: [(&str, &[SymbolKind]); 1] =
    [("sql", &[SymbolKind::Function, SymbolKind::Type])];

/// Whether `path` is source in a language codeglance does not outline that
/// may define one of `kinds`.
pub fn other_code_may_define(path: &str, kinds: &[SymbolKind]) -> bool {
    let extension = extension(path);
    match NARROW_OTHER_CODE
        .iter()
        .find(|(narrow, _)| *narrow == extension)
    {
        Some((_, defines)) => kinds.iter().any(|kind| defines.contains(kind)),
        None => OTHER_CODE.contains(&extension.as_str()),
    }
}

/// Whether `path` is source in a language codeglance outlines or knows as code.
pub(crate) fn is_code_path(path: &str) -> bool {
    thread_local! {
        static CODE: Outliners = Outliners::code();
    }
    if CODE.with(|outliners| outliners.for_path(path).is_some()) {
        return true;
    }
    let ext = extension(path);
    OTHER_CODE.contains(&ext.as_str()) || NARROW_OTHER_CODE.iter().any(|(narrow, _)| *narrow == ext)
}

/// The extension of `path`, lowercased, without the dot.
pub(crate) fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}
