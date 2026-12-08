//! The answer to one search of a refused grep: where the names it looks
//! for are defined, as find_symbol lists them - or, when the grep asks for
//! the lines around each match (`-A`, `-B`, `-C`), their source, as
//! `codeglance read <name> --in <path>` prints it: the grep wants the
//! body, and an answer with only the place would be followed by a read.

use super::command::Search;
use super::files::Files;
use super::pattern::{self, Wanted};
use crate::body::READ_MAX;
use crate::repo::Root;
use crate::shown::shown;
use crate::tools::{Exact, Tools};
use std::path::Path;

/// The refusal for one search of the command: the definitions it looks
/// for, when the tools know every name it looks for at some path it names.
pub fn answer(search: &Search, cwd: &Path) -> Option<String> {
    let all = pattern::wanted(&search.patterns, search.dialect)?;
    let here = std::fs::canonicalize(cwd).ok()?;
    let mut places: Vec<String> = Vec::new();
    let mut found = Vec::new();
    let mut reads = Vec::new();
    for wanted in &all {
        let mut files = Vec::new();
        for path in &search.paths {
            let place = definitions(&cwd.join(path), wanted, &search.files)?;
            // A path the name is not defined at may still hold the text
            // the grep matches (`docs` beside `src`): an answer without it
            // would drop that silently, so the grep runs.
            let lines = place.found?;
            if place.file {
                // A name defined in many files (`tests`, `new`) is not
                // what a grep of one file is after: it runs.
                if defined_widely(&place.root, wanted) {
                    return None;
                }
                files.extend(place.target.clone());
            }
            let lines = match search.context {
                true => Tools::standard(&place.root)
                    .read_symbol(&wanted.name, place.target.as_deref())
                    .ok()?,
                false => lines,
            };
            let target = place.target.filter(|target| !places.contains(target));
            places.extend(target);
            found.push(match place.root.dir() == here {
                true => lines,
                false => format!(
                    "paths from {}:\n{lines}",
                    shown(&place.root.dir().to_string_lossy())
                ),
            });
        }
        reads.push(read_command(&wanted.name, &files));
    }
    let found = found.join("\n");
    let under = match places.is_empty() {
        true => String::new(),
        false => format!(" under {}", places.join(", ")),
    };
    let names: Vec<String> = all
        .iter()
        .map(|wanted| format!("`{}`", wanted.name))
        .collect();
    let (names, reads) = (names.join(", "), reads.join(", "));
    let (is, it) = match all.len() {
        1 => ("is", "it"),
        _ => ("are", "they"),
    };
    if search.context {
        let rest = match search.alone {
            true => String::new(),
            false => " Run the rest of the command again without this grep.".to_owned(),
        };
        return Some(format!(
            "codeglance knows where {names} {is} defined{under}, and this grep asks for the \
             lines around {it}: the source, as {reads} prints it:\n\
             {found}\n\
             That is what the grep was after.{rest} For every place {it} {is} used, grep the \
             name alone."
        ));
    }
    let next = match search.alone {
        true => format!("Read those lines, or the source in one call with read_symbol ({reads})."),
        false => format!(
            "Run the command again with {reads} in place of this grep: \
             it prints the source, and the rest of the command runs as you wrote it."
        ),
    };
    Some(format!(
        "codeglance knows where {names} {is} defined{under}, which this grep looks for:\n\
         {found}\n\
         {next} For every place {it} {is} used, grep the name alone."
    ))
}

/// The read that prints the definition of `name`: in the one file of
/// `files` the grep names, when it names one, since read_symbol shows only
/// the first few of a name.
fn read_command(name: &str, files: &[String]) -> String {
    match files {
        [file] => format!("`codeglance read {name} --in {file}`"),
        _ => format!("`codeglance read {name}`"),
    }
}

/// Whether more files of the repository at `root` define `wanted` than
/// read_symbol shows.
fn defined_widely(root: &Root, wanted: &Wanted) -> bool {
    let everywhere =
        Tools::standard(root).exact_definitions(&wanted.name, &wanted.kinds, None, &|_| true);
    matches!(everywhere, Ok(Exact::Found { total, .. }) if total > READ_MAX)
}

/// What the tools know of a name at one path of the grep.
struct Place {
    /// As find_symbol lists them, the paths from `root`; `None` for none.
    found: Option<String>,
    /// The path as the tools name it; `None` for a whole repository.
    target: Option<String>,
    /// Whether the path is a file, not a directory.
    file: bool,
    root: Root,
}

/// The definitions `wanted` in the files `files` keeps at `path`, a file or
/// a directory; `None` when the path is no place of a repository the tools
/// can read, or holds source they do not outline that may define it.
fn definitions(path: &Path, wanted: &Wanted, files: &Files) -> Option<Place> {
    let path = std::fs::canonicalize(path).ok()?;
    let dir = match path.is_dir() {
        true => path.as_path(),
        false => path.parent()?,
    };
    let root = Root::find(dir).ok()?;
    let target = path.strip_prefix(root.dir()).ok()?.to_str()?;
    let target = (!target.is_empty()).then_some(target);
    let found = match Tools::standard(&root)
        .exact_definitions(&wanted.name, &wanted.kinds, target, &|path| {
            files.keeps(path)
        })
        .ok()?
    {
        Exact::Found { lines, .. } => Some(lines),
        Exact::Nowhere => None,
        Exact::Unknown => return None,
    };
    Some(Place {
        found,
        target: target.map(str::to_owned),
        file: !path.is_dir(),
        root,
    })
}
