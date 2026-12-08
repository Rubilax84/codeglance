//! `PreToolUse`: a grep in Bash that looks for where a name is defined
//! (`grep -rn "class OrdersService" src`, `rg "fn total"`) is refused when
//! codeglance knows where, and the refusal is the answer: the definitions
//! of that name under the grep's path, as find_symbol lists them. The
//! agent gets in one line what the grep would have told it in a page.
//!
//! It refuses only with an answer. A command it cannot read, a pattern
//! that names no one definition, a path outside a repository or one git
//! ignores, a path holding source in a language it does not outline that
//! names it (Python, Go: the grep would find definitions there too; SQL
//! only for a function or a type), a name nothing it outlines defines as
//! the keyword says (a `type of` where only a method `of` is) - each runs
//! as asked. A filter naming the files searched (`--include`, `-g`, `-t`)
//! narrows the answer to them. A grep for the bare name, every use, is
//! never judged. A grep of named files for a name more files define than
//! read_symbol shows (`mod tests`) runs; one for another name is answered
//! with the read of that file (`--in`). The answer lists what the outlines
//! hold, so a definition they miss (a class inside a function) is not in
//! it: a refused grep made again right after runs, once.

mod command;
mod files;
mod pattern;
mod program;

use super::board_memory::Memory;
use super::hatch::Hatch;
use super::{BASH_TOOL, home};
use crate::body::READ_MAX;
use crate::repo::Root;
use crate::tools::{Exact, Tools};
use command::Search;
use files::Files;
use pattern::Wanted;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The longest command, in characters, refused for a grep inside it: the
/// agent sends all of it again, a heredoc or a script included, and past
/// about a hundred tokens that costs more than the grep's lines would.
pub const RESEND_LIMIT: usize = 400;

/// The guard's name for the refused calls it keeps.
const REFUSED_FILE: &str = "grep-refused";
/// Said at the end of a refusal that can be made again.
const WAY_PAST: &str = "If the grep must run as written, make this same call again and it runs.";

pub struct GrepGuard {
    /// The folder sessions keep their own files in; without an absolute
    /// one a refusal has no way past it.
    sessions: PathBuf,
}

impl GrepGuard {
    pub fn new(sessions: PathBuf) -> Self {
        GrepGuard { sessions }
    }

    /// Why the Bash call of this `PreToolUse` event should not run, with
    /// what it was after; `None` to let it run.
    pub fn refusal(&self, event: &Value) -> Option<String> {
        if event["tool_name"].as_str() != Some(BASH_TOOL) {
            return None;
        }
        let command = event["tool_input"]["command"].as_str()?;
        let cwd = Path::new(event["cwd"].as_str()?);
        let resendable = command.chars().count() <= RESEND_LIMIT;
        let answer = command::searches(command, home().as_deref())
            .iter()
            .filter(|search| search.alone || resendable)
            .find_map(|search| answer(search, cwd))?;
        let memory = self
            .sessions
            .is_absolute()
            .then(|| Memory::of(&self.sessions, event))
            .flatten();
        let Some(memory) = memory else {
            return Some(answer);
        };
        let hatch = Hatch::new(&memory, REFUSED_FILE);
        if hatch.take(event) {
            return None;
        }
        hatch.open(event);
        Some(format!("{answer} {WAY_PAST}"))
    }
}

/// The refusal for one search of the command: the definitions it looks
/// for, when the tools know every name it looks for at some path it names.
fn answer(search: &Search, cwd: &Path) -> Option<String> {
    let all = pattern::wanted(&search.patterns, search.dialect)?;
    let here = std::fs::canonicalize(cwd).ok()?;
    let mut places: Vec<String> = Vec::new();
    let mut found = Vec::new();
    let mut reads = Vec::new();
    for wanted in &all {
        let before = found.len();
        let mut files = Vec::new();
        for path in &search.paths {
            let place = definitions(&cwd.join(path), wanted, &search.files)?;
            let Some(lines) = place.found else {
                continue;
            };
            if place.file {
                // A name defined in many files (`tests`, `new`) is not
                // what a grep of one file is after: it runs.
                if defined_widely(&place.root, wanted) {
                    return None;
                }
                files.extend(place.target.clone());
            }
            let target = place.target.filter(|target| !places.contains(target));
            places.extend(target);
            found.push(match place.root == here {
                true => lines,
                false => format!("paths from {}:\n{lines}", place.root.display()),
            });
        }
        if found.len() == before {
            return None;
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
fn defined_widely(root: &Path, wanted: &Wanted) -> bool {
    let Ok(root) = Root::find(root) else {
        return false;
    };
    let everywhere =
        Tools::standard(&root).exact_definitions(&wanted.name, &wanted.kinds, None, &|_| true);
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
    root: PathBuf,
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
        root: root.dir().to_path_buf(),
    })
}
