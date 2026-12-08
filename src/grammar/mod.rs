//! Grammars that are not compiled in: a tree-sitter grammar built as a
//! shared library, installed with `codeglance grammar add`, loaded the first
//! time a file of its language is outlined. A language's grammar can add
//! more to the binary than all the rest of it, so each is paid for only by
//! those who read that language. A new one is an entry in `grammars.json`
//! and an outliner (`outline::Loaded`).
//!
//! What may be loaded: only a library whose SHA-256 is the one the
//! compiled-in manifest pins for this platform, a regular file that it and
//! its folder are owned by this user or root and writable by nobody else,
//! and whose grammar is of an ABI this tree-sitter reads. A `--from` file
//! and a download are checked against the same sum before they are placed.
//!
//! The window between hashing a library and loading it is left open: the
//! loader opens a path, not the bytes it hashed. Only this user or root can
//! write the file or its folder (it is checked), and either already runs
//! code as this user, so closing it (loading a private copy) would cost a
//! write of the whole library per process and buy nothing.

mod cli;
mod load;
pub mod manifest;
mod registry;
pub mod store;
pub mod trust;

pub use cli::{Action, run};
pub use registry::Installed;

use manifest::Entry;
use std::fmt;
use std::sync::{Arc, OnceLock};
use tree_sitter::Language;

/// The grammars an outliner may read with.
pub trait Grammars: Send + Sync {
    /// Whether `extension` (lowercase, no dot) is `language`'s; reads nothing.
    fn claims(&self, language: &str, extension: &str) -> bool;
    /// The grammar of `language`, loaded on the first call and kept.
    fn load(&self, language: &str) -> Result<Language, Unavailable>;
}

/// The grammars of this process, shared by every outliner.
pub fn installed() -> Arc<dyn Grammars> {
    static INSTALLED: OnceLock<Arc<Installed>> = OnceLock::new();
    INSTALLED
        .get_or_init(|| Arc::new(Installed::standard()))
        .clone()
}

/// Why a language's grammar is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The manifest names no such language.
    Unknown,
    /// No library was built for this platform.
    NotForPlatform,
    NotInstalled,
    /// A library is there and was not loaded: why.
    Refused(String),
}

/// A grammar that is not there, said as the line an answer about a file of
/// its language ends with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailable {
    pub name: String,
    pub language: String,
    pub why: Why,
}

impl Unavailable {
    fn new(entry: &Entry, why: Why) -> Unavailable {
        Unavailable {
            name: entry.name.clone(),
            language: entry.language.clone(),
            why,
        }
    }

    fn unknown(language: &str) -> Unavailable {
        Unavailable {
            name: language.to_owned(),
            language: language.to_owned(),
            why: Why::Unknown,
        }
    }
}

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Unavailable {
            name,
            language,
            why,
        } = self;
        match why {
            Why::Unknown => write!(f, "codeglance has no grammar for `{language}`"),
            Why::NotForPlatform => write!(f, "{name} is not available for this platform"),
            Why::NotInstalled => write!(
                f,
                "{name} is not installed: codeglance grammar add {language}"
            ),
            Why::Refused(reason) => write!(
                f,
                "{name} was refused ({reason}): codeglance grammar add {language} installs it again"
            ),
        }
    }
}
