//! Where a file's code is not code: its comments and the text of its
//! strings, which a name found by its spelling is no use in; its import
//! statements, which bring a name in rather than use it, with the modules
//! they name; and the names it gives itself (`names`): members' keys and
//! local bindings. Read once a blob with the grammar of the file's outliner and
//! kept by blob id (`cache`), so a search over every file parses none of
//! the files it has seen before.

mod cache;
mod names;
mod read;

pub use cache::{CodeRegions, DiskRegions, MemoryRegions, REGIONS_FOLDER, RegionCache};
pub(crate) use read::from_tree;
pub use read::read;

use serde::{Deserialize, Serialize};
use std::ops::Range;

/// A module an import names by a string: `'./cart'`, `"fmt"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub spec: String,
    /// `export ... from`: the file passes the module's names on, as a
    /// barrel does.
    pub reexport: bool,
}

/// Byte ranges, each list in the order of the file and none overlapping.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Regions {
    /// Comments and the text of strings, a template's `${...}` left out.
    #[serde(with = "pairs")]
    pub prose: Vec<Range<usize>>,
    /// `import`, `export ... from`, `use`, `mod name;`.
    #[serde(with = "pairs")]
    pub imports: Vec<Range<usize>>,
    /// Names of members it declares or sets: `DE` of `{ DE: 'Germany' }`.
    #[serde(with = "pairs")]
    pub keys: Vec<Range<usize>>,
    /// Names of locals it binds: `held` of `const held = 1`, a parameter.
    /// In no particular order.
    #[serde(with = "pairs")]
    pub bindings: Vec<Range<usize>>,
    pub sources: Vec<Source>,
}

impl Regions {
    pub fn is_prose(&self, at: usize) -> bool {
        within(&self.prose, at)
    }

    pub fn is_import(&self, at: usize) -> bool {
        within(&self.imports, at)
    }

    pub fn is_key(&self, at: usize) -> bool {
        within(&self.keys, at)
    }

    /// The text of each name the file binds.
    pub fn bound<'t>(&self, text: &'t str) -> impl Iterator<Item = (usize, &'t str)> {
        self.bindings
            .iter()
            .filter_map(|range| Some((range.start, text.get(range.clone())?)))
    }
}

fn within(ranges: &[Range<usize>], at: usize) -> bool {
    let after = ranges.partition_point(|range| range.start <= at);
    after > 0 && ranges[after - 1].contains(&at)
}

/// A range kept as `[start, end]`: thousands of them a file, so not as
/// `{"start": .., "end": ..}`.
mod pairs {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::ops::Range;

    pub fn serialize<S: Serializer>(ranges: &[Range<usize>], to: S) -> Result<S::Ok, S::Error> {
        let pairs: Vec<[usize; 2]> = ranges.iter().map(|r| [r.start, r.end]).collect();
        pairs.serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Range<usize>>, D::Error> {
        let pairs = Vec::<[usize; 2]>::deserialize(from)?;
        Ok(pairs.into_iter().map(|[start, end]| start..end).collect())
    }
}
