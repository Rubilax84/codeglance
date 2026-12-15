//! The structural questions codeglance answers, the same for the CLI
//! and MCP; semantic search is `search::Search`.
//! Each call scans git again, so an edit made a second ago is seen.

use crate::body::{Body, READ_MAX, Wanted};
use crate::cache::{FileCache, MemoryCache, Remembered};
use crate::dead;
use crate::find::{self, Definition};
use crate::named::Naming;
use crate::nx;
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::ranked;
use crate::render::{self, MAX_LINES};
use crate::repo::git::CALL_LIMIT;
use crate::repo::{LoneFile, NoRepository, Repo, RepoSource, Root, Target};
use crate::scope::{self, Scope};
use crate::several::{self, Answer};
use crate::shown::echoed;
use crate::unsearched::Unsearched;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Tools {
    source: Box<dyn RepoSource>,
    outlines: Outlines,
}

impl Tools {
    pub fn new(source: Box<dyn RepoSource>, outlines: Outlines) -> Tools {
        Tools { source, outlines }
    }

    /// The tools for `root` with the cache on disk and every language,
    /// for a command or tool call.
    pub fn standard(root: &Root) -> Tools {
        Tools::standard_within(root, CALL_LIMIT)
    }

    /// `standard`, each git command of a scan stopped past `limit`.
    pub fn standard_within(root: &Root, limit: Duration) -> Tools {
        let cache = Remembered::new(Box::new(FileCache::new(&root.cache())));
        let outlines = Outlines::new(Box::new(cache), Outliners::standard());
        Tools::new(root.source_within(limit), outlines)
    }

    /// The tools of a server started outside every repository: each answer
    /// says so. Nothing is outlined, so nothing is kept on disk.
    pub fn nowhere(start: PathBuf) -> Tools {
        Tools::new(Box::new(NoRepository::new(start)), kept_in_memory())
    }

    pub fn list_projects(&self) -> Result<String> {
        let repo = self.scan()?;
        Ok(render::projects(&nx::discover(&repo)))
    }

    /// Without a budget, only the first `MAX_LINES` files of the scope are
    /// outlined; with one, every file is, and the code of the repository
    /// read once more to rank them (`ranked`).
    pub fn map_project(&self, target: &str, budget: Option<usize>) -> Result<String> {
        let repo = self.scan()?;
        let scope = scope::resolve(&repo, &nx::discover(&repo), target)?;
        let paths: Vec<&str> = match &scope {
            Scope::File(path) => vec![path.as_str()],
            _ => repo
                .files_under(scope.dir())
                .map(|(path, _)| path)
                .collect(),
        };
        let outlined = budget.map_or(MAX_LINES, |_| paths.len());
        let mut rows = Vec::new();
        for path in paths.iter().take(outlined) {
            rows.push((path.to_string(), self.outlines.of(&repo, path)?));
        }
        Ok(match budget {
            None => render::project_map(&scope, &rows, paths.len() - rows.len()),
            Some(budget) => {
                let naming = Naming::find(&repo, &self.outlines, &ranked::exported_names(&rows))?;
                ranked::fitted(&scope, &ranked::rank(&rows, &naming), budget)
            }
        })
    }

    /// The definitions of `target` nothing seems to use (`dead`).
    pub fn dead_code(&self, target: Option<&str>) -> Result<String> {
        let repo = self.scan()?;
        Ok(dead::render(&dead::unused(&repo, &self.outlines, target)?))
    }

    pub fn map_file(&self, path: &str) -> Result<String> {
        let repo = self.scan()?;
        match repo.resolve(path)? {
            Target::File(path) => {
                let outline = render::file_outline(&self.outlines.of(&repo, &path)?);
                Ok(match self.outlines.missing(&path) {
                    Some(missing) => format!("{outline}\n{missing}"),
                    None => outline,
                })
            }
            Target::Dir(_) => bail!("`{}` is a directory: map_project shows it", echoed(path)),
        }
    }

    /// Where each name in `names` is defined; several at once as
    /// `several` joins them.
    pub fn find_symbol(&self, names: &str, target: Option<&str>) -> Result<String> {
        let repo = self.scan()?;
        let code = self.code_files(&repo, target)?;
        several::answer(names, |name| {
            let (found, unsearched) = self.definitions(&repo, name, &code)?;
            let (kept, total) = find::rank(name, found);
            let answer = render::definitions(name, &kept, total);
            Ok(Answer::found(match total {
                0 => unsearched.after_nothing_found(answer),
                _ => unsearched.after(answer),
            }))
        })
    }

    /// The source of the definitions named exactly `name`, or `Class.method`;
    /// with none of that name, the ones that start with it, as find_symbol
    /// lists them. Several names at once as `several` joins them.
    pub fn read_symbol(&self, names: &str, target: Option<&str>) -> Result<String> {
        let repo = self.scan()?;
        let code = self.code_files(&repo, target)?;
        several::answer(names, |name| self.read_one(&repo, name, &code))
    }

    /// `read_symbol` of one name in `repo`, scanned already, among `code`.
    fn read_one(&self, repo: &Repo, asked: &str, code: &[String]) -> Result<Answer> {
        let wanted = Wanted::parse(asked);
        let (found, unsearched) = self.definitions(repo, wanted.name, code)?;
        let (exact, others): (Vec<_>, Vec<_>) = found
            .into_iter()
            .partition(|definition| wanted.is(definition));
        if exact.is_empty() {
            let (kept, total) = find::rank(wanted.name, others);
            let answer = render::no_exact(asked, wanted.name, &kept, total);
            return Ok(Answer {
                text: unsearched.after_nothing_found(answer),
                missing: Some(unsearched.after_nothing_found(render::no_exact_line(asked, total))),
            });
        }
        let (mut exact, total) = find::rank(wanted.name, exact);
        let hidden = exact.split_off(READ_MAX.min(exact.len()));
        let mut bodies = Vec::new();
        for definition in exact {
            let source = repo.read(&definition.path)?;
            bodies.push(Body::cut(definition, &source));
        }
        let left = total - bodies.len();
        Ok(Answer::found(
            unsearched.after(render::bodies(&bodies, &hidden, left)),
        ))
    }

    /// The code files of `target`, the files a definition is looked for
    /// in, resolved once for every name of a call.
    fn code_files(&self, repo: &Repo, target: Option<&str>) -> Result<Vec<String>> {
        Ok(scope::paths(repo, target)?
            .into_iter()
            .filter(|path| self.outlines.defines(path))
            .collect())
    }

    /// Every definition whose name starts with `name`, from the outlines of
    /// the `code` files, through the same cache, and those of them too
    /// large to outline or unreadable; a document is not opened.
    fn definitions(
        &self,
        repo: &Repo,
        name: &str,
        code: &[String],
    ) -> Result<(Vec<Definition>, Unsearched)> {
        let found = self.outlines.each(repo, code, |path, outline| {
            (
                find::matches(name, path, &outline.symbols),
                outline.parsed_as,
                outline.parse_errors,
            )
        })?;
        let mut definitions = Vec::new();
        let mut unsearched = Unsearched::default();
        for (path, (matched, parsed_as, parse_errors)) in code.iter().zip(found) {
            definitions.extend(matched);
            unsearched.note(path, &parsed_as);
            if parse_errors {
                unsearched.note_parse_errors(path);
            }
        }
        Ok((definitions, unsearched))
    }

    /// The repository as git has it now, for questions asked of it
    /// together.
    pub fn scan(&self) -> Result<Repo> {
        self.source.scan()
    }
}

/// Outlines kept only as long as the tools live, for every language.
fn kept_in_memory() -> Outlines {
    Outlines::new(Box::<MemoryCache>::default(), Outliners::standard())
}

/// The outline of `file` outside every repository, the file read alone
/// and nothing kept on disk; `None` when it is not a regular file.
pub fn outline_alone(file: &Path) -> Option<Result<String>> {
    let lone = LoneFile::at(file)?;
    let name = lone.name().to_owned();
    Some(Tools::new(Box::new(lone), kept_in_memory()).map_file(&name))
}
