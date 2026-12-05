//! The sizes past which a grown type is asked whether it still does one
//! job, and which of them a type is past: the review's question and
//! `review --strict`'s verdict come from this one list.

use super::grown::Shape;
use std::fmt;

/// Past this many methods of its own a type is asked whether it still
/// does one job.
pub const MANY_METHODS: usize = 15;
/// Past this many fields, the same.
pub const MANY_FIELDS: usize = 10;
/// Past this many injected dependencies, the same.
pub const MANY_DEPS: usize = 6;

/// One size of a type and the most it may be; in the order a review
/// names them.
struct Limit {
    what: &'static str,
    most: usize,
    size: fn(&Shape) -> usize,
}

const LIMITS: [Limit; 3] = [
    Limit {
        what: "methods",
        most: MANY_METHODS,
        size: Shape::methods,
    },
    Limit {
        what: "fields",
        most: MANY_FIELDS,
        size: fields,
    },
    Limit {
        what: "deps",
        most: MANY_DEPS,
        size: deps,
    },
];

/// A grown type past one limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Breach {
    pub name: String,
    /// The file it is defined in.
    pub path: String,
    pub what: &'static str,
    pub has: usize,
    pub most: usize,
}

/// `src/cart.ts: Cart has 7 deps, past 6`.
impl fmt::Display for Breach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} has {} {}, past {}",
            self.path, self.name, self.has, self.what, self.most
        )
    }
}

/// Each limit `shape` is past; none at a limit.
pub fn breaches(shape: &Shape) -> Vec<Breach> {
    LIMITS
        .iter()
        .map(|limit| (limit, (limit.size)(shape)))
        .filter(|(limit, has)| *has > limit.most)
        .map(|(limit, has)| Breach {
            name: shape.name.clone(),
            path: shape.parts[0].path.clone(),
            what: limit.what,
            has,
            most: limit.most,
        })
        .collect()
}

fn fields(shape: &Shape) -> usize {
    shape.fields
}

fn deps(shape: &Shape) -> usize {
    shape.deps
}
