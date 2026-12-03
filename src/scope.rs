//! What a tool's `target` names: a project (by name or import alias), a
//! directory, or one file.

use crate::nx::{self, Project};
use crate::repo::{Repo, Target};
use anyhow::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Project(Project),
    Dir(String),
    File(String),
}

impl Scope {
    /// The directory whose files the scope covers ("" is the repository).
    pub fn dir(&self) -> &str {
        match self {
            Scope::Project(project) => &project.root,
            Scope::Dir(dir) => dir,
            Scope::File(path) => path,
        }
    }
}

/// A project name or alias wins over a path of the same spelling; a path
/// goes through the repository's guard.
pub fn resolve(repo: &Repo, projects: &[Project], target: &str) -> Result<Scope> {
    let target = target.trim();
    let named = projects
        .iter()
        .find(|p| p.name == target)
        .or_else(|| projects.iter().find(|p| p.alias.as_deref() == Some(target)));
    if let Some(project) = named {
        return Ok(Scope::Project(project.clone()));
    }
    Ok(match repo.resolve(target)? {
        Target::File(path) => Scope::File(path),
        Target::Dir(dir) => Scope::Dir(dir),
    })
}

/// The files `target` covers, as find_symbol and search_code look through
/// them; without one, the whole repository with each copy of a file once.
pub fn paths(repo: &Repo, target: Option<&str>) -> Result<Vec<String>> {
    let Some(target) = target else {
        return Ok(repo.distinct().map(|(path, _)| path.to_owned()).collect());
    };
    let dir = resolve(repo, &nx::discover(repo), target)?.dir().to_owned();
    Ok(match repo.blob(&dir) {
        Some(_) => vec![dir],
        None => repo
            .files_under(&dir)
            .map(|(path, _)| path.to_owned())
            .collect(),
    })
}
