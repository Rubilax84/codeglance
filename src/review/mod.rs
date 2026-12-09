//! What a reviewer asks of each definition a change adds or rewrites: who
//! uses it, and which test names it. Found by name on whole identifiers in
//! code, never in a comment or a string (`uses`), then judged (`evidence`):
//! a file's own symbol of the name is not it, a method is reached through
//! its type, and a place in a file that imports the definition's module
//! (`imports`) is a use, the rest a name only, listed after. A language
//! server's references are exact but take a project load to start. Each
//! type the change grows is measured whole beside them, every `impl` of it
//! counted.

mod access;
mod alias;
mod by_lines;
mod changed;
mod evidence;
mod grown;
mod imports;
mod limits;
pub mod pull_request;
mod render;
mod uses;

pub use evidence::{Renamed, Uses};
pub use grown::{Part, Shape};
pub use limits::{Breach, MANY_DEPS, MANY_FIELDS, MANY_METHODS};
pub use render::{FILES_SHOWN, LINES_SHOWN, ROWS_MAX};
pub use uses::Place;

use crate::cache::FileCache;
use crate::cache_dir::CacheDir;
use crate::diff;
use crate::find::Definition;
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::regions::{CodeRegions, DiskRegions};
use crate::repo::{RepoSource, SingleRoot};
use crate::search::is_test;
use anyhow::Result;
use imports::Imports;
use std::collections::BTreeSet;
use std::path::PathBuf;
use uses::Found;

/// A changed definition with the places that name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub definition: Definition,
    /// In code that is not a test.
    pub used: Uses,
    pub tests: Uses,
}

/// A review as text, and each limit a type it grows is past.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub text: String,
    pub breaches: Vec<Breach>,
}

pub struct Review {
    source: Box<dyn RepoSource>,
    outlines: Outlines,
    regions: CodeRegions,
}

impl Review {
    pub fn new(source: Box<dyn RepoSource>, outlines: Outlines, regions: CodeRegions) -> Review {
        Review {
            source,
            outlines,
            regions,
        }
    }

    /// The repository at `root`, its outlines and regions cached on disk;
    /// code only.
    pub fn standard(root: PathBuf) -> Review {
        let cache = CacheDir::of(&root);
        let outlines = Outlines::new(Box::new(FileCache::new(&cache)), Outliners::code());
        let regions = CodeRegions::new(Box::new(DiskRegions::new(&cache)), Outliners::code());
        Review::new(Box::new(SingleRoot::new(root)), outlines, regions)
    }

    pub fn review(&self, reference: &str) -> Result<String> {
        Ok(self.verdict(reference)?.text)
    }

    /// The review, and the limits its grown types are past, from one
    /// pass over the repository.
    pub fn verdict(&self, reference: &str) -> Result<Verdict> {
        let (rows, shapes) = self.measure(reference)?;
        Ok(Verdict {
            text: render::review(&rows, &shapes, reference),
            breaches: shapes.iter().flat_map(limits::breaches).collect(),
        })
    }

    /// One row per definition the change since `reference` touched, in
    /// the order of the files and lines.
    pub fn rows(&self, reference: &str) -> Result<Vec<Row>> {
        Ok(self.measure(reference)?.0)
    }

    /// Each type the change since `reference` grew, whole.
    pub fn shapes(&self, reference: &str) -> Result<Vec<Shape>> {
        Ok(self.measure(reference)?.1)
    }

    fn measure(&self, reference: &str) -> Result<(Vec<Row>, Vec<Shape>)> {
        let repo = self.source.scan()?;
        let hunks = diff::since(repo.root(), reference)?;
        let changed = changed::definitions(&repo, &self.outlines, &hunks)?;
        let grown = grown::grown(&changed);
        let names: BTreeSet<&str> = changed
            .iter()
            .map(|d| d.name.as_str())
            .chain(grown.iter().map(|(name, _)| name.as_str()))
            .collect();
        let found = uses::find(&repo, &self.outlines, &self.regions, &names)?;
        let imports = Imports::standard(&repo, &self.regions);
        let rows = changed
            .iter()
            .map(|definition| row(definition, &found, &imports))
            .collect();
        let shapes = grown::shapes(&repo, &self.outlines, &grown, &found)?;
        Ok((rows, shapes))
    }
}

/// The places that use `definition`, those in tests apart.
fn row(definition: &Definition, found: &Found, imports: &Imports) -> Row {
    let (tests, used) = evidence::uses(definition, found, imports)
        .partition(|place| place.in_test || is_test(&place.path));
    Row {
        definition: definition.clone(),
        used,
        tests,
    }
}
