//! The structural questions codeglance answers, the same for the CLI
//! and MCP; semantic search is `search::Search`.
//! Each call scans git again, so an edit made a second ago is seen.

use crate::body::{Body, READ_MAX, Wanted};
use crate::cache::{FileCache, MemoryCache, Remembered};
use crate::find::{self, Definition};
use crate::nx;
use crate::outline::{self, Outliners, SymbolKind};
use crate::outlines::Outlines;
use crate::render::{self, MAX_LINES};
use crate::repo::{NoRepository, Repo, RepoSource, Root, Target};
use crate::scope::{self, Scope};
use anyhow::{Result, bail};
use std::path::PathBuf;

pub struct Tools {
    source: Box<dyn RepoSource>,
    outlines: Outlines,
}

impl Tools {
    pub fn new(source: Box<dyn RepoSource>, outlines: Outlines) -> Tools {
        Tools { source, outlines }
    }

    /// The tools for `root` with the cache on disk and every language.
    pub fn standard(root: &Root) -> Tools {
        let cache = Remembered::new(Box::new(FileCache::new(root.dir())));
        let outlines = Outlines::new(Box::new(cache), Outliners::standard());
        Tools::new(root.source(), outlines)
    }

    /// The tools of a server started outside every repository: each answer
    /// says so. Nothing is outlined, so nothing is kept on disk.
    pub fn nowhere(start: PathBuf) -> Tools {
        let outlines = Outlines::new(Box::<MemoryCache>::default(), Outliners::standard());
        Tools::new(Box::new(NoRepository::new(start)), outlines)
    }

    pub fn list_projects(&self) -> Result<String> {
        let repo = self.scan()?;
        Ok(render::projects(&nx::discover(&repo)))
    }

    /// Only the first `MAX_LINES` files of the scope are outlined.
    pub fn map_project(&self, target: &str) -> Result<String> {
        let repo = self.scan()?;
        let scope = scope::resolve(&repo, &nx::discover(&repo), target)?;
        let paths: Vec<&str> = match &scope {
            Scope::File(path) => vec![path.as_str()],
            _ => repo
                .files_under(scope.dir())
                .map(|(path, _)| path)
                .collect(),
        };
        let mut rows = Vec::new();
        for path in paths.iter().take(MAX_LINES) {
            rows.push((path.to_string(), self.outlines.of(&repo, path)?));
        }
        Ok(render::project_map(&scope, &rows, paths.len() - rows.len()))
    }

    pub fn map_file(&self, path: &str) -> Result<String> {
        let repo = self.scan()?;
        match repo.resolve(path)? {
            Target::File(path) => Ok(render::file_outline(&self.outlines.of(&repo, &path)?)),
            Target::Dir(_) => bail!("`{path}` is a directory: map_project shows it"),
        }
    }

    pub fn find_symbol(&self, name: &str, target: Option<&str>) -> Result<String> {
        let name = asked(name)?;
        let repo = self.scan()?;
        let (kept, total) = find::rank(name, self.definitions(&repo, name, target)?);
        Ok(render::definitions(name, &kept, total))
    }

    /// The definitions named exactly `name` that are one of `kinds`, as
    /// find_symbol lists them; `None` when there is none, or when `target`
    /// holds source the tools do not outline, which may define it too.
    pub fn exact_definitions(
        &self,
        name: &str,
        kinds: &[SymbolKind],
        target: Option<&str>,
    ) -> Result<Option<String>> {
        let name = asked(name)?;
        let repo = self.scan()?;
        if self.holds_other_code(&repo, target, kinds)? {
            return Ok(None);
        }
        let exact: Vec<Definition> = self
            .definitions(&repo, name, target)?
            .into_iter()
            .filter(|definition| definition.name == name && kinds.contains(&definition.kind))
            .collect();
        if exact.is_empty() {
            return Ok(None);
        }
        let (kept, total) = find::rank(name, exact);
        Ok(Some(render::definitions(name, &kept, total)))
    }

    /// The source of the definitions named exactly `name`, or `Class.method`;
    /// with none of that name, the ones that start with it, as find_symbol
    /// lists them.
    pub fn read_symbol(&self, name: &str, target: Option<&str>) -> Result<String> {
        let asked = asked(name)?;
        let wanted = Wanted::parse(asked);
        let repo = self.scan()?;
        let (exact, others): (Vec<_>, Vec<_>) = self
            .definitions(&repo, wanted.name, target)?
            .into_iter()
            .partition(|definition| wanted.is(definition));
        if exact.is_empty() {
            let (kept, total) = find::rank(wanted.name, others);
            return Ok(render::no_exact(asked, wanted.name, &kept, total));
        }
        let (exact, total) = find::rank(wanted.name, exact);
        let mut bodies = Vec::new();
        for definition in exact.into_iter().take(READ_MAX) {
            let source = repo.read(&definition.path)?;
            bodies.push(Body::cut(definition, &source));
        }
        Ok(render::bodies(&bodies, total))
    }

    /// Whether `target` holds source in a language the tools do not
    /// outline, whose definitions of one of `kinds` only a grep would find.
    fn holds_other_code(
        &self,
        repo: &Repo,
        target: Option<&str>,
        kinds: &[SymbolKind],
    ) -> Result<bool> {
        Ok(scope::paths(repo, target)?.iter().any(|path| {
            !self.outlines.defines(path) && outline::other_code_may_define(path, kinds)
        }))
    }

    /// Every definition whose name starts with `name`, from the outlines of
    /// the code files, through the same cache; a document is not opened.
    fn definitions(
        &self,
        repo: &Repo,
        name: &str,
        target: Option<&str>,
    ) -> Result<Vec<Definition>> {
        let code: Vec<String> = scope::paths(repo, target)?
            .into_iter()
            .filter(|path| self.outlines.defines(path))
            .collect();
        let found = self.outlines.each(repo, &code, |path, outline| {
            find::matches(name, path, &outline.symbols)
        })?;
        Ok(found.into_iter().flatten().collect())
    }

    fn scan(&self) -> Result<Repo> {
        self.source.scan()
    }
}

/// The name asked for, without the spaces around it.
fn asked(name: &str) -> Result<&str> {
    match name.trim() {
        "" => bail!("give a name to look for"),
        name => Ok(name),
    }
}
