//! Where the name a grep asked for is defined, read only from the files the
//! grep printed: at most `MOST_FILES` of them, each outlined on its own,
//! never a scan of the repository. A file is named by the path the grep
//! printed, or, for a grep of one file that prints no path, by that path.
//! An answer is given only when it is whole and the tools give the same
//! one: every file in a repository within the session's reach, outlined
//! without a parse error and not ignored by git, and one or two
//! definitions of exactly that name between them.

use super::search::Search;
use crate::find::{self, Definition};
use crate::hook::read_guard::{ignored_by_git, repository_of};
use crate::outline::Outliners;
use crate::outlines::{self, MAX_PARSE_BYTES};
use crate::regular_file::read_regular;
use crate::roots::Reach;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The most files a grep may have printed for its answer to be read: past
/// them the name is defined, or written, in too many places for one hint.
pub const MOST_FILES: usize = 2;
/// The most definitions a hint names.
pub const MOST_PLACES: usize = 2;
/// The most lines of the grep's output looked at.
const LINES_READ: usize = 400;
/// What separates the path from the rest in a grep's line.
const SEPARATOR: char = ':';

/// One definition, named by the path as the grep printed it.
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    pub shown: String,
    pub definition: Definition,
}

/// The definitions `search` asked for, from the files its `printed`
/// output names under `cwd`; `None` unless there are one to
/// `MOST_PLACES` of them and the answer is whole.
pub fn places(
    search: &Search,
    printed: &str,
    cwd: &Path,
    outliners: &Outliners,
) -> Option<Vec<Place>> {
    let name = &search.wanted.name;
    let base = cwd.join(&search.dir);
    let shown = printed_files(printed, name, &base, &search.paths);
    if shown.is_empty() || shown.len() > MOST_FILES {
        return None;
    }
    let reach = Reach::of_cwd(cwd)?;
    let mut places = Vec::new();
    let mut files = Vec::new();
    for path in shown {
        let file = std::fs::canonicalize(base.join(&path)).ok()?;
        let root = repository_of(&file).filter(|root| reach.holds(root))?;
        let relative = file.strip_prefix(root).ok()?.to_str()?.to_owned();
        let outline = outlines::parse(
            outliners,
            &relative,
            &read_regular(&file, MAX_PARSE_BYTES as u64)?,
        );
        if outline.parse_errors {
            return None;
        }
        let exact = find::matches(name, &relative, &outline.symbols)
            .into_iter()
            .filter(|found| &found.name == name && search.wanted.kinds.contains(&found.kind));
        places.extend(exact.map(|definition| Place {
            shown: path.clone(),
            definition,
        }));
        files.push(file);
    }
    let ignored = || !ignored_by_git(files.iter().map(PathBuf::as_path)).is_empty();
    match places.len() {
        1..=MOST_PLACES if !ignored() => Some(places),
        _ => None,
    }
}

/// The files the grep printed a line holding `name` of, as it printed
/// them: the text before a line's first `:` when that is a file under
/// `base`; for a grep of one file, which prints no path, that file.
fn printed_files(printed: &str, name: &str, base: &Path, paths: &[String]) -> BTreeSet<String> {
    let lines = printed
        .lines()
        .take(LINES_READ)
        .filter(|line| line.contains(name));
    let mut shown = BTreeSet::new();
    let mut any = false;
    for line in lines {
        any = true;
        if let Some((path, _)) = line.split_once(SEPARATOR)
            && !path.is_empty()
            && base.join(path).is_file()
        {
            shown.insert(path.to_owned());
        }
    }
    match paths {
        [one] if any && shown.is_empty() && base.join(one).is_file() => {
            BTreeSet::from([one.clone()])
        }
        _ => shown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_are_the_paths_the_lines_start_with() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        for file in ["src/a.rs", "src/b.rs"] {
            std::fs::write(dir.path().join(file), "").unwrap();
        }
        let printed = "src/a.rs:3:fn total() {}\nsrc/a.rs:9:    total()\n\
                       src/b.rs:1:// fn total\nsrc/c.rs:1:fn total\nnot a path: total\n\
                       src/b.rs:2:fn other";
        let files = printed_files(printed, "total", dir.path(), &["src".into()]);
        assert_eq!(
            files,
            BTreeSet::from(["src/a.rs".into(), "src/b.rs".into()])
        );
        let one = printed_files("3:fn total() {}", "total", dir.path(), &["src/a.rs".into()]);
        assert_eq!(one, BTreeSet::from(["src/a.rs".into()]));
        assert!(printed_files("", "total", dir.path(), &["src/a.rs".into()]).is_empty());
        assert!(printed_files("fn sum", "total", dir.path(), &["src/a.rs".into()]).is_empty());
        assert!(printed_files("fn total", "total", dir.path(), &["src".into()]).is_empty());
    }
}
