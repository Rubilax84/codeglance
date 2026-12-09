//! The answer to one search of a refused grep: where the names it looks
//! for are defined, as find_symbol lists them - or, when the grep asks for
//! the lines around each match (`-A`, `-B`, `-C`), their source, as
//! `codeglance read <name> --in <path>` prints it: the grep wants the
//! body, and an answer with only the place would be followed by a read.

use super::command::Search;
use super::files::Files;
use super::known::{Known, Scanned};
use super::pattern::{self, Wanted};
use crate::body::READ_MAX;
use crate::find::Asked;
use crate::hook::command_paths::CommandPaths;
use crate::roots::Reach;
use crate::shown::shown;
use crate::tools::Exact;
use std::path::{Path, PathBuf};

/// The most paths a grep answered names: past it, the grep runs - each
/// path is a repository to find, and the answer would be as long as the
/// grep's lines.
pub const MOST_PATHS: usize = 8;

/// Said under the answer to a grep that searches a folder's ignored files
/// too: the tools read only what git keeps, so the answer is not all of it.
const UNSEARCHED: &str = "(Files git ignores were not searched; this grep would search them too.)";

/// The refusal for one search of the command: the definitions it looks
/// for, when the tools know every name it looks for at some path it names.
pub fn answer(search: &Search, cwd: &Path) -> Option<String> {
    if search.paths.len() > MOST_PATHS {
        return None;
    }
    let all = pattern::wanted(&search.patterns, search.dialect)?;
    let here = std::fs::canonicalize(cwd).ok()?;
    let command_paths = CommandPaths::at(&here);
    let mut known = Known::within(Reach::of_cwd(cwd)?);
    let mut places: Vec<String> = Vec::new();
    let mut found = Vec::new();
    let mut reads = Vec::new();
    let mut calls = Vec::new();
    let mut names = Vec::new();
    let mut folders = false;
    for wanted in &all {
        let question = asked(wanted, search);
        let mut files = Vec::new();
        let mut targets = Vec::new();
        let mut longer = false;
        for path in &search.paths {
            let place = definitions(&mut known, &cwd.join(path), question, &search.files)?;
            let scanned = known.at(&place.dir)?;
            // A path the name is not defined at may still hold the text
            // the grep matches (`docs` beside `src`): an answer without it
            // would drop that silently, so the grep runs.
            let lines = place.found?;
            if place.file {
                // A name defined in many files (`tests`, `new`) is not
                // what a grep of one file is after: it runs.
                if defined_widely(scanned, question) {
                    return None;
                }
                targets.extend(place.target.clone());
                files.extend(
                    place
                        .target
                        .as_deref()
                        .map(|target| command_paths.named(scanned.root.dir(), target)),
                );
            }
            longer |= place.longer_names;
            folders |= !place.file;
            let lines = match search.context {
                // The body read of the name would leave out the longer
                // names the grep also shows.
                true if place.longer_names => return None,
                true => scanned
                    .tools
                    .read_symbol_in(&scanned.repo, &wanted.name, place.target.as_deref())
                    .ok()?,
                false => lines,
            };
            let target = place.target.filter(|target| !places.contains(target));
            places.extend(target);
            found.push(match scanned.root.dir() == here {
                true => lines,
                false => format!(
                    "paths from {}:\n{lines}",
                    shown(&scanned.root.dir().to_string_lossy())
                ),
            });
        }
        reads.push(read_command(&wanted.name, &files));
        calls.push(read_call(&wanted.name, &targets));
        names.push(match longer {
            true => format!("names starting with `{}`", wanted.name),
            false => format!("`{}`", wanted.name),
        });
    }
    let found = found.join("\n");
    let under = match places.is_empty() {
        true => String::new(),
        false => format!(" under {}", places.join(", ")),
    };
    let plural = names.len() > 1 || names.iter().any(|name| name.starts_with("names"));
    let (names, reads, calls) = (names.join(", "), reads.join(", "), calls.join(", "));
    let (is, it) = match plural {
        false => ("is", "it"),
        true => ("are", "they"),
    };
    let found = match search.ignored && folders {
        true => format!("{found}\n{UNSEARCHED}"),
        false => found,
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
        true => format!(
            "Read those lines, or the source in one call: {calls} from the codeglance MCP \
             server, or {reads} in Bash."
        ),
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
/// `files` the grep names (from the cwd, where the command runs), when it
/// names one, since read_symbol shows only the first few of a name.
fn read_command(name: &str, files: &[String]) -> String {
    match files {
        [file] => format!("`codeglance read {name} --in {file}`"),
        _ => format!("`codeglance read {name}`"),
    }
}

/// The read_symbol call that answers like `read_command`: in the one file
/// the grep names, from its repository's top level as the tool takes it.
fn read_call(name: &str, targets: &[String]) -> String {
    match targets {
        [target] => format!("`read_symbol name=\"{name}\" target=\"{target}\"`"),
        _ => format!("`read_symbol name=\"{name}\"`"),
    }
}

/// What the grep asks of the tools for `wanted`: the longer names too
/// when its pattern ends at the name and it matches more than whole words.
fn asked<'a>(wanted: &'a Wanted, search: &Search) -> Asked<'a> {
    Asked {
        name: &wanted.name,
        kinds: &wanted.kinds,
        longer: wanted.open && !search.whole_words,
    }
}

/// Whether more files of the repository define what `question` takes than
/// read_symbol shows.
fn defined_widely(scanned: &Scanned, question: Asked) -> bool {
    let everywhere = scanned
        .tools
        .exact_definitions(&scanned.repo, question, None, &|_| true);
    matches!(everywhere, Ok(Exact::Found { total, .. }) if total > READ_MAX)
}

/// What the tools know of a name at one path of the grep.
struct Place {
    /// As find_symbol lists them, the paths from the repository; `None`
    /// for none.
    found: Option<String>,
    /// Whether one of them has a longer name than the one asked for.
    longer_names: bool,
    /// The path as the tools name it; `None` for a whole repository.
    target: Option<String>,
    /// Whether the path is a file, not a directory.
    file: bool,
    /// The directory the repository was found from.
    dir: PathBuf,
}

/// The definitions `question` takes in the files `files` keeps at `path`,
/// a file or a directory; `None` when the path is no place of a repository
/// the tools can read, or holds source they do not outline that may
/// define it.
fn definitions(known: &mut Known, path: &Path, question: Asked, files: &Files) -> Option<Place> {
    let path = std::fs::canonicalize(path).ok()?;
    let dir = match path.is_dir() {
        true => path.clone(),
        false => path.parent()?.to_path_buf(),
    };
    let scanned = known.at(&dir)?;
    let target = path.strip_prefix(scanned.root.dir()).ok()?.to_str()?;
    let target = (!target.is_empty()).then_some(target);
    let keeps = |path: &str| files.keeps(path);
    let (found, longer_names) = match scanned
        .tools
        .exact_definitions(&scanned.repo, question, target, &keeps)
        .ok()?
    {
        Exact::Found {
            lines,
            longer_names,
            ..
        } => (Some(lines), longer_names),
        Exact::Nowhere => (None, false),
        Exact::Unknown => return None,
    };
    Some(Place {
        found,
        longer_names,
        target: target.map(str::to_owned),
        file: !path.is_dir(),
        dir,
    })
}
