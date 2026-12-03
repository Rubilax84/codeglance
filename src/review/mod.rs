//! What a reviewer asks of each definition a change adds or rewrites: who
//! uses it, and which test names it. Found by name, as grep would but on
//! whole identifiers, so a name inside a longer one or on a comment line
//! is no use. A method shares its name with every method of that name in
//! other classes, which the reviewer judges: a language server's
//! references are exact but take a project load to start.

mod changed;
mod render;
mod uses;

pub use render::{FILES_SHOWN, LINES_SHOWN, ROWS_MAX};
pub use uses::Place;

use crate::cache::FileCache;
use crate::diff;
use crate::find::Definition;
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::repo::{RepoSource, SingleRoot};
use crate::search::is_test;
use anyhow::Result;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// A changed definition with the places that name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub definition: Definition,
    /// In code that is not a test.
    pub used: Vec<Place>,
    pub tests: Vec<Place>,
}

pub struct Review {
    source: Box<dyn RepoSource>,
    outlines: Outlines,
}

impl Review {
    pub fn new(source: Box<dyn RepoSource>, outlines: Outlines) -> Review {
        Review { source, outlines }
    }

    /// The repository at `root`, its outlines cached on disk; code only.
    pub fn standard(root: PathBuf) -> Review {
        let outlines = Outlines::new(Box::new(FileCache::new(&root)), Outliners::code());
        Review::new(Box::new(SingleRoot::new(root)), outlines)
    }

    pub fn review(&self, reference: &str) -> Result<String> {
        Ok(render::rows(&self.rows(reference)?, reference))
    }

    /// One row per definition the change since `reference` touched, in
    /// the order of the files and lines.
    pub fn rows(&self, reference: &str) -> Result<Vec<Row>> {
        let repo = self.source.scan()?;
        let hunks = diff::since(repo.root(), reference)?;
        let changed = changed::definitions(&repo, &self.outlines, &hunks)?;
        let names: BTreeSet<&str> = changed.iter().map(|d| d.name.as_str()).collect();
        let found = uses::find(&repo, &self.outlines, &names)?;
        Ok(changed
            .iter()
            .map(|definition| row(definition, found.get(&definition.name)))
            .collect())
    }
}

/// The places that name `definition`, its own lines left out.
fn row(definition: &Definition, places: Option<&Vec<Place>>) -> Row {
    let own = |place: &&Place| {
        place.path == definition.path
            && (definition.line..=definition.end_line).contains(&place.line)
    };
    let (tests, used) = places
        .into_iter()
        .flatten()
        .filter(|place| !own(place))
        .cloned()
        .partition(|place| place.in_test || is_test(&place.path));
    Row {
        definition: definition.clone(),
        used,
        tests,
    }
}
