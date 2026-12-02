//! The four questions codeglance answers, the same for the CLI and MCP.
//! Each call scans git again, so an edit made a second ago is seen.

use crate::cache::FileCache;
use crate::find;
use crate::nx;
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::render::{self, MAX_LINES};
use crate::repo::{Repo, RepoSource, SingleRoot, Target};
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
    pub fn standard(root: PathBuf) -> Tools {
        let cache = FileCache::new(&root);
        let outlines = Outlines::new(Box::new(cache), Outliners::standard());
        Tools::new(Box::new(SingleRoot::new(root)), outlines)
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

    /// Reads only the files an outliner knows, through the same cache.
    pub fn find_symbol(&self, name: &str, target: Option<&str>) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            bail!("give a name to look for");
        }
        let repo = self.scan()?;
        let dir = match target {
            Some(target) => scope::resolve(&repo, &nx::discover(&repo), target)?
                .dir()
                .to_owned(),
            None => String::new(),
        };
        let mut found = Vec::new();
        let files = match repo.blob(&dir) {
            Some(_) => vec![dir.as_str()],
            None => repo.files_under(&dir).map(|(path, _)| path).collect(),
        };
        for path in files.into_iter().filter(|path| self.outlines.reads(path)) {
            let outline = self.outlines.of(&repo, path)?;
            found.extend(find::matches(name, path, &outline.symbols));
        }
        let (kept, total) = find::rank(name, found);
        Ok(render::definitions(name, &kept, total))
    }

    fn scan(&self) -> Result<Repo> {
        self.source.scan()
    }
}
