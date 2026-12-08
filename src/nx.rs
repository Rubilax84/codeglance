//! Projects as an Nx-style monorepo declares them: a `project.json` per
//! project, import aliases in `tsconfig.base.json`.

use crate::jsonc;
use crate::repo::Repo;
use serde::Deserialize;
use std::collections::BTreeMap;

pub const PROJECT_FILE: &str = "project.json";
pub const TSCONFIG_BASE: &str = "tsconfig.base.json";
const WILDCARD: &str = "*";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    /// Its directory, "" for a project at the repository root.
    pub root: String,
    pub tags: Vec<String>,
    pub source_root: Option<String>,
    pub alias: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectFile {
    name: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    source_root: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tsconfig {
    compiler_options: Option<CompilerOptions>,
}

#[derive(Deserialize)]
struct CompilerOptions {
    #[serde(default)]
    paths: BTreeMap<String, Vec<String>>,
}

/// Every project git knows, sorted by name, a worktree's copy of one left
/// out; a `project.json` that does not parse is left out rather than
/// failing the whole list.
pub fn discover(repo: &Repo) -> Vec<Project> {
    let mut projects: Vec<Project> = repo
        .distinct()
        .filter_map(|(path, _)| project_dir(path))
        .filter_map(|dir| read_project(repo, dir))
        .collect();
    projects.sort_by(|a, b| a.name.cmp(&b.name));
    assign_aliases(repo, &mut projects);
    projects
}

fn project_dir(path: &str) -> Option<&str> {
    match path.strip_suffix(PROJECT_FILE)? {
        "" => Some(""),
        dir => dir.strip_suffix('/'),
    }
}

fn read_project(repo: &Repo, dir: &str) -> Option<Project> {
    let file = match dir {
        "" => PROJECT_FILE.to_owned(),
        _ => format!("{dir}/{PROJECT_FILE}"),
    };
    let text = String::from_utf8(repo.read(&file).ok()?).ok()?;
    let parsed: ProjectFile = serde_json::from_str(&jsonc::to_json(&text)).ok()?;
    let fallback = || dir.rsplit('/').next().unwrap_or(dir).to_owned();
    Some(Project {
        name: parsed.name.unwrap_or_else(fallback),
        root: dir.to_owned(),
        tags: parsed.tags,
        source_root: parsed.source_root,
        alias: None,
    })
}

/// An alias belongs to the deepest project whose root holds its target.
fn assign_aliases(repo: &Repo, projects: &mut [Project]) {
    let Some(paths) = read_paths(repo) else {
        return;
    };
    for (alias, targets) in paths {
        if alias.contains(WILDCARD) {
            continue;
        }
        let Some(target) = targets.first() else {
            continue;
        };
        let target = target.trim_start_matches("./");
        let owner = projects
            .iter_mut()
            .filter(|p| p.root.is_empty() || target.starts_with(&format!("{}/", p.root)))
            .max_by_key(|p| p.root.len());
        if let Some(project) = owner
            && project.alias.is_none()
        {
            project.alias = Some(alias);
        }
    }
}

/// The `paths` of `tsconfig.base.json`: an alias and the files it stands for.
pub(crate) fn read_paths(repo: &Repo) -> Option<BTreeMap<String, Vec<String>>> {
    let text = String::from_utf8(repo.read(TSCONFIG_BASE).ok()?).ok()?;
    let parsed: Tsconfig = serde_json::from_str(&jsonc::to_json(&text)).ok()?;
    Some(parsed.compiler_options?.paths)
}
