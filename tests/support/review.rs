//! A review of a repository's last change, and the places it counts as
//! uses of a changed definition.

use super::TempRepo;
use codeglance::cache::MemoryCache;
use codeglance::outline::Outliners;
use codeglance::outlines::Outlines;
use codeglance::regions::{CodeRegions, MemoryRegions};
use codeglance::repo::SingleRoot;
use codeglance::review::{Review, Uses};

pub fn review_with(repo: &TempRepo, outliners: fn() -> Outliners) -> Review {
    Review::new(
        Box::new(SingleRoot::new(repo.root().to_path_buf())),
        Outlines::new(Box::<MemoryCache>::default(), outliners()),
        CodeRegions::new(Box::<MemoryRegions>::default(), outliners()),
    )
}

/// `path:line` of each place, the uses, then `|`, then the names only;
/// `-` for none.
pub fn uses_of(repo: &TempRepo, name: &str) -> String {
    let rows = review_with(repo, Outliners::code).rows("HEAD").unwrap();
    let row = rows
        .iter()
        .find(|row| {
            let d = &row.definition;
            d.parent
                .as_ref()
                .map_or(d.name.clone(), |p| format!("{p}.{}", d.name))
                == name
        })
        .unwrap_or_else(|| panic!("{name} not reviewed: {rows:?}"));
    let at = |uses: &Uses| {
        let list = |places: &[codeglance::review::Place]| {
            places
                .iter()
                .map(|p| format!("{}:{}", p.path, p.line))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let list = |places: &[codeglance::review::Place]| match places.is_empty() {
            true => "-".to_owned(),
            false => list(places),
        };
        format!("{} | {}", list(&uses.confirmed), list(&uses.by_name))
    };
    format!("{} / tests {}", at(&row.used), at(&row.tests))
}

/// Commits `files`, then changes `path` to `changed`.
pub fn changed(files: &[(&str, &str)], path: &str, changed: &str) -> TempRepo {
    let repo = TempRepo::new();
    for (file, text) in files {
        repo.write(file, text);
    }
    repo.commit();
    repo.write(path, changed);
    repo
}
