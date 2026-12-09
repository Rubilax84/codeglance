//! What a change reaches through its callers: the symbols that use a
//! changed definition (`Row::used`) are its callers, the symbols that name
//! those are their callers, and so up to a few levels; the tests among
//! them are reached, the closer the fewer levels between. Found by name,
//! like the direct uses, in one pass over the code a level (`uses::find`),
//! never through types or imports: approximate, both ways. A name that
//! stands in too many places (`new`, `run`) is not followed, nor are the
//! names past the most a level takes, so a common name costs one lookup.

use super::Row;
use super::uses::{self, Found, Hit, Place};
use crate::outlines::Outlines;
use crate::regions::CodeRegions;
use crate::repo::Repo;
use crate::search::is_test;
use anyhow::Result;
use std::collections::BTreeSet;

/// How many levels of callers a review follows when not told: the callers
/// of the changed definition, and theirs.
pub const CHAIN_DEPTH: usize = 2;
/// The most it follows, whatever it is told.
pub const CHAIN_DEPTH_MAX: usize = 3;
/// The most caller names one level looks up, all definitions together.
pub const CHAIN_NAMES_MAX: usize = 64;
/// A caller whose name stands in more places than this is not followed.
pub const CHAIN_HITS_MAX: usize = 200;
/// What separates a member from its type in `Place::within`.
const MEMBER: char = '.';

/// A test that reaches a changed definition, `level` calls away: 1 names
/// it, 2 names a caller of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reached {
    pub place: Place,
    pub level: usize,
}

/// What one changed definition reaches beyond its direct uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reach {
    /// The callers above the direct ones, each once with its level: 2 is
    /// a caller of a direct caller.
    pub callers: Vec<(usize, String)>,
    /// Every test that reaches it, the closest first: each level's are
    /// found after the one below.
    pub tests: Vec<Reached>,
    /// The callers not followed: their names were too common, or past
    /// the most a level looks up.
    pub cut: usize,
}

impl Reach {
    /// Whether it says more than the direct uses and tests do.
    pub fn beyond_direct(&self) -> bool {
        !self.callers.is_empty() || self.cut > 0 || self.tests.iter().any(|t| t.level > 1)
    }
}

/// The name a caller is called by: `open` of `Shop.open`.
fn called_by(within: &str) -> String {
    within.rsplit(MEMBER).next().unwrap_or(within).to_owned()
}

/// Each row's reach, `depth` levels of callers up (at most
/// `CHAIN_DEPTH_MAX`): one pass over the code for each level past the first.
pub fn reach(
    repo: &Repo,
    outlines: &Outlines,
    regions: &CodeRegions,
    rows: &[Row],
    depth: usize,
) -> Result<Vec<Reach>> {
    let depth = depth.clamp(1, CHAIN_DEPTH_MAX);
    let mut reaches: Vec<Reach> = rows.iter().map(direct_tests).collect();
    let mut seen: Vec<BTreeSet<String>> = rows.iter().map(own_names).collect();
    let mut frontiers: Vec<Vec<String>> = rows
        .iter()
        .zip(&mut seen)
        .map(|(row, seen)| callers_in(row.used.places(), seen))
        .collect();
    for level in 2..=depth {
        let names = level_names(&mut frontiers, &mut reaches);
        if names.is_empty() {
            break;
        }
        let asked: BTreeSet<&str> = names.iter().map(String::as_str).collect();
        let found = uses::find(repo, outlines, regions, &asked)?;
        for ((frontier, reach), seen) in frontiers.iter_mut().zip(&mut reaches).zip(&mut seen) {
            let mut next = Vec::new();
            for caller in frontier.drain(..) {
                let hits = found.hits.get(&caller).map_or(&[][..], Vec::as_slice);
                if hits.len() > CHAIN_HITS_MAX {
                    reach.cut += 1;
                    continue;
                }
                for hit in hits.iter().filter(|hit| calls(hit, &caller, &found)) {
                    if is_test_place(&hit.place) {
                        add_test(reach, &hit.place, level);
                    } else if let Some(within) = &hit.place.within
                        && seen.insert(within.clone())
                    {
                        reach.callers.push((level, within.clone()));
                        next.push(called_by(within));
                    }
                }
            }
            *frontier = next;
        }
    }
    Ok(reaches)
}

/// The tests that name the definition itself, at level 1.
fn direct_tests(row: &Row) -> Reach {
    let mut reach = Reach::default();
    for place in row.tests.places() {
        add_test(&mut reach, place, 1);
    }
    reach
}

/// The names a definition goes by, so a caller never leads back to it.
fn own_names(row: &Row) -> BTreeSet<String> {
    let d = &row.definition;
    let mut names = BTreeSet::from([d.name.clone()]);
    if let Some(parent) = &d.parent {
        names.insert(format!("{parent}{MEMBER}{}", d.name));
    }
    names
}

/// The symbols `places` (uses outside tests) stand in, each once and not
/// seen before.
fn callers_in<'p>(
    places: impl Iterator<Item = &'p Place>,
    seen: &mut BTreeSet<String>,
) -> Vec<String> {
    places
        .filter_map(|place| place.within.as_deref())
        .filter(|within| seen.insert((*within).to_owned()))
        .map(called_by)
        .collect()
}

/// The names every frontier looks up at this level, at most
/// `CHAIN_NAMES_MAX`; a caller past it is dropped and counted as cut.
fn level_names(frontiers: &mut [Vec<String>], reaches: &mut [Reach]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (frontier, reach) in frontiers.iter_mut().zip(reaches) {
        frontier.retain(|caller| {
            let fits = names.len() < CHAIN_NAMES_MAX || names.contains(caller);
            if fits {
                names.insert(caller.clone());
            } else {
                reach.cut += 1;
            }
            fits
        });
    }
    names
}

/// Whether `hit` is a call of `caller` rather than a declaration of its
/// name, an import or a local of the name. A place inside the caller
/// itself leads to it, which is seen already.
fn calls(hit: &Hit, caller: &str, found: &Found) -> bool {
    let declared = found.files.get(&hit.place.path).is_some_and(|facts| {
        facts
            .declares
            .get(caller)
            .is_some_and(|lines| lines.contains(&hit.place.line))
    });
    !hit.imported && !hit.binds && !declared
}

fn is_test_place(place: &Place) -> bool {
    place.in_test || is_test(&place.path)
}

/// `place` as a test reached at `level`, unless that test is listed
/// already: a test is its symbol in its file, or its line outside every
/// symbol, so one that names a caller on five lines is one test.
fn add_test(reach: &mut Reach, place: &Place, level: usize) {
    let known = reach.tests.iter().any(|test| {
        test.place.path == place.path
            && match (&test.place.within, &place.within) {
                (Some(known), Some(new)) => known == new,
                _ => test.place.line == place.line,
            }
    });
    if !known {
        reach.tests.push(Reached {
            place: place.clone(),
            level,
        });
    }
}
