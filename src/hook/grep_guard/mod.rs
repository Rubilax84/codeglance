//! `PreToolUse`: a grep in Bash that looks for where a name is defined
//! (`grep -rn "class OrdersService" src`, `rg "fn total"`) is refused when
//! codeglance knows where, and the refusal is the answer: the definitions
//! of that name under the grep's path, as find_symbol lists them. The
//! agent gets in one line what the grep would have told it in a page.
//!
//! It refuses only with an answer. A command it cannot read, a pattern
//! that names no one definition, a path outside a repository or one git
//! ignores, a name nothing it outlines defines as the keyword says (a
//! `type of` where only a method `of` is) - each runs as asked. A grep
//! for the bare name, every use, is never judged.

mod command;
mod pattern;

use super::BASH_TOOL;
use crate::repo::Root;
use crate::tools::Tools;
use pattern::Wanted;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct GrepGuard;

impl GrepGuard {
    /// Why the Bash call of this `PreToolUse` event should not run, with
    /// what it was after; `None` to let it run.
    pub fn refusal(&self, event: &Value) -> Option<String> {
        if event["tool_name"].as_str() != Some(BASH_TOOL) {
            return None;
        }
        let search = command::search(event["tool_input"]["command"].as_str()?)?;
        let wanted = pattern::wanted(&search.pattern)?;
        let name = &wanted.name;
        let cwd = Path::new(event["cwd"].as_str()?);
        let here = std::fs::canonicalize(cwd).ok()?;
        let mut places = Vec::new();
        let mut found = Vec::new();
        for path in &search.paths {
            let place = definitions(&cwd.join(path), &wanted)?;
            let Some(lines) = place.found else {
                continue;
            };
            places.extend(place.target);
            found.push(match place.root == here {
                true => lines,
                false => format!("paths from {}:\n{lines}", place.root.display()),
            });
        }
        if found.is_empty() {
            return None;
        }
        let found = found.join("\n");
        let under = match places.is_empty() {
            true => String::new(),
            false => format!(" under {}", places.join(", ")),
        };
        Some(format!(
            "codeglance knows where `{name}` is defined{under}, which this grep looks for:\n\
             {found}\n\
             Read those lines, or the source in one call with read_symbol \
             (`codeglance read {name}`). For every place it is used, grep the name alone."
        ))
    }
}

/// What the tools know of a name at one path of the grep.
struct Place {
    /// As find_symbol lists them, the paths from `root`; `None` for none.
    found: Option<String>,
    /// The path as the tools name it; `None` for a whole repository.
    target: Option<String>,
    root: PathBuf,
}

/// The definitions `wanted` at `path`, a file or a directory; `None` when
/// the path is no place of a repository the tools can read.
fn definitions(path: &Path, wanted: &Wanted) -> Option<Place> {
    let path = std::fs::canonicalize(path).ok()?;
    let dir = match path.is_dir() {
        true => path.as_path(),
        false => path.parent()?,
    };
    let root = Root::find(dir).ok()?;
    let target = path.strip_prefix(root.dir()).ok()?.to_str()?;
    let target = (!target.is_empty()).then_some(target);
    let found = Tools::standard(&root)
        .exact_definitions(&wanted.name, wanted.kinds, target)
        .ok()?;
    Some(Place {
        found,
        target: target.map(str::to_owned),
        root: root.dir().to_path_buf(),
    })
}
