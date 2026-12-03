//! Which files to look at and which of their lines: those a change since
//! a ref touched, or every line of the files named.

use super::outside;
use crate::diff::{self, Lines};
use crate::repo::{Repo, Target as Known};
use crate::search::is_test;
use anyhow::Result;
use std::path::Path;

/// What to find similar code for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changes {
    /// The code a change since this git ref added or rewrote.
    Since(String),
    /// Every chunk of these files or directories.
    Files(Vec<String>),
}

/// Where a file's text comes from.
#[derive(Debug)]
pub enum Origin {
    /// A file git knows, read through the repository's guard.
    Repo,
    /// A file outside every repository, named on the command line.
    Outside(Vec<u8>),
}

/// A file to probe and the lines of it that count (`None`: all of them).
#[derive(Debug)]
pub struct Target {
    pub path: String,
    pub origin: Origin,
    pub lines: Option<Vec<Lines>>,
}

impl Target {
    /// Whether a chunk on `start..=end` is one the change touched.
    pub fn touches(&self, start: usize, end: usize) -> bool {
        self.lines
            .as_ref()
            .is_none_or(|lines| lines.iter().any(|l| l.overlaps(start, end)))
    }
}

/// The files of `changes` that `reads` accepts (source an outliner reads).
pub fn collect(
    repo: &Repo,
    changes: &Changes,
    reads: &dyn Fn(&str) -> bool,
) -> Result<Vec<Target>> {
    let mut targets = Vec::new();
    match changes {
        Changes::Since(reference) => {
            for (path, lines) in diff::since(repo.root(), reference)? {
                if repo.blob(&path).is_some() && probed(&path, reads) {
                    targets.push(known(path, Some(lines)));
                }
            }
        }
        Changes::Files(inputs) => {
            for input in inputs {
                named(repo, input, reads, &mut targets)?;
            }
        }
    }
    Ok(targets)
}

/// A path git knows goes through the guard; anything else is read only
/// when it is absolute and lies outside every repository (a relative path
/// means one in the repository, as everywhere in codeglance).
fn named(
    repo: &Repo,
    input: &str,
    reads: &dyn Fn(&str) -> bool,
    targets: &mut Vec<Target>,
) -> Result<()> {
    match repo.resolve(input) {
        Ok(Known::File(path)) => targets.extend(probed(&path, reads).then(|| known(path, None))),
        Ok(Known::Dir(dir)) => targets.extend(
            repo.files_under(&dir)
                .filter(|(path, _)| probed(path, reads))
                .map(|(path, _)| known(path.to_owned(), None)),
        ),
        Err(_) if Path::new(input).is_absolute() && reads(input) => targets.push(Target {
            path: input.to_owned(),
            origin: Origin::Outside(outside::read(input)?),
            lines: None,
        }),
        Err(error) => return Err(error),
    }
    Ok(())
}

/// A repository file worth probing: source, and not a test, spec, story,
/// fixture or mock, whose likeness to the code it exercises is expected.
fn probed(path: &str, reads: &dyn Fn(&str) -> bool) -> bool {
    reads(path) && !is_test(path)
}

fn known(path: String, lines: Option<Vec<Lines>>) -> Target {
    Target {
        path,
        origin: Origin::Repo,
        lines,
    }
}
