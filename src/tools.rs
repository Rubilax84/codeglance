//! The structural questions codeglance answers, the same for the CLI
//! and MCP; semantic search is `search::Search`.
//! Each call scans git again, so an edit made a second ago is seen.

use crate::body::{Body, READ_MAX, Wanted};
use crate::cache::{FileCache, MemoryCache, Remembered};
use crate::dead;
use crate::find::{self, Asked, Definition};
use crate::named::Naming;
use crate::nx;
use crate::outline::{self, Outliners, SymbolKind};
use crate::outlines::Outlines;
use crate::ranked;
use crate::render::{self, MAX_LINES};
use crate::repo::git::CALL_LIMIT;
use crate::repo::{LoneFile, NoRepository, Repo, RepoSource, Root, Target};
use crate::scope::{self, Scope};
use crate::shown::echoed;
use crate::unsearched::Unsearched;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The most files in a language the tools do not outline that are read to
/// see whether they name a definition asked for, and the most bytes of
/// them: past either, they are taken to define it, as a grep there might.
pub const OTHER_CODE_READ_FILES: usize = 256;
pub const OTHER_CODE_READ_BYTES: u64 = 16 << 20;

/// What the tools know of the definitions of a name in some files.
#[derive(Debug, PartialEq, Eq)]
pub enum Exact {
    /// As find_symbol lists them, how many there are in all, and whether
    /// one has a longer name than the one asked for.
    Found {
        lines: String,
        total: usize,
        longer_names: bool,
    },
    /// None is there.
    Nowhere,
    /// Source the tools do not outline, or a file no answer could name,
    /// may hold one: only a grep can say.
    Unknown,
}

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

    pub fn find_symbol(&self, name: &str, target: Option<&str>) -> Result<String> {
        let name = asked(name)?;
        let repo = self.scan()?;
        let (found, unsearched) = self.definitions(&repo, name, target)?;
        let (kept, total) = find::rank(name, found);
        let answer = render::definitions(name, &kept, total);
        Ok(match total {
            0 => unsearched.after_nothing_found(answer),
            _ => unsearched.after(answer),
        })
    }

    /// The definitions `question` takes (named `name`, or starting with it,
    /// and one of its kinds) in the files of `target` in `repo` that
    /// `keeps` takes; unknown when one of those files is source the tools
    /// do not outline that names it, which may define it too, or code too
    /// large to outline or unreadable.
    pub fn exact_definitions(
        &self,
        repo: &Repo,
        question: Asked,
        target: Option<&str>,
        keeps: &dyn Fn(&str) -> bool,
    ) -> Result<Exact> {
        let name = asked(question.name)?;
        let question = Asked { name, ..question };
        let mut paths = scope::paths(repo, target)?;
        paths.retain(|path| keeps(path));
        if repo.hides_any() || self.other_code_may_define(repo, &paths, name, question.kinds) {
            return Ok(Exact::Unknown);
        }
        let (found, unsearched) = self.definitions_among(repo, name, paths)?;
        // A file read up to a parse error that holds the name may define
        // it past the error, which a grep would find.
        let partly_named = || {
            unsearched
                .partly()
                .iter()
                .any(|path| repo.read(path).map_or(true, |bytes| names(&bytes, name)))
        };
        if !unsearched.is_empty() || partly_named() {
            return Ok(Exact::Unknown);
        }
        let exact: Vec<Definition> = found
            .into_iter()
            .filter(|definition| question.takes(definition))
            .collect();
        if exact.is_empty() {
            return Ok(Exact::Nowhere);
        }
        let longer_names = exact.iter().any(|definition| definition.name != name);
        let (kept, total) = find::rank(name, exact);
        Ok(Exact::Found {
            lines: render::definitions(name, &kept, total),
            total,
            longer_names,
        })
    }

    /// The source of the definitions named exactly `name`, or `Class.method`;
    /// with none of that name, the ones that start with it, as find_symbol
    /// lists them.
    pub fn read_symbol(&self, name: &str, target: Option<&str>) -> Result<String> {
        self.read_symbol_in(&self.scan()?, name, target)
    }

    /// `read_symbol` in `repo`, scanned already.
    pub fn read_symbol_in(&self, repo: &Repo, name: &str, target: Option<&str>) -> Result<String> {
        let asked = asked(name)?;
        let wanted = Wanted::parse(asked);
        let (found, unsearched) = self.definitions(repo, wanted.name, target)?;
        let (exact, others): (Vec<_>, Vec<_>) = found
            .into_iter()
            .partition(|definition| wanted.is(definition));
        if exact.is_empty() {
            let (kept, total) = find::rank(wanted.name, others);
            let answer = render::no_exact(asked, wanted.name, &kept, total);
            return Ok(unsearched.after_nothing_found(answer));
        }
        let (mut exact, total) = find::rank(wanted.name, exact);
        let hidden = exact.split_off(READ_MAX.min(exact.len()));
        let mut bodies = Vec::new();
        for definition in exact {
            let source = repo.read(&definition.path)?;
            bodies.push(Body::cut(definition, &source));
        }
        let left = total - bodies.len();
        Ok(unsearched.after(render::bodies(&bodies, &hidden, left)))
    }

    /// Whether one of `paths` is source in a language the tools do not
    /// outline that may define `name` as one of `kinds`, which only a grep
    /// would find: one that names it, or more of them than are read.
    fn other_code_may_define(
        &self,
        repo: &Repo,
        paths: &[String],
        name: &str,
        kinds: &[SymbolKind],
    ) -> bool {
        let other: Vec<&String> = paths
            .iter()
            .filter(|path| {
                !self.outlines.defines(path) && outline::other_code_may_define(path, kinds)
            })
            .collect();
        if other.len() > OTHER_CODE_READ_FILES {
            return true;
        }
        let mut read = 0;
        other.iter().any(|path| {
            let Ok(bytes) = repo.read(path) else {
                return true;
            };
            read += bytes.len() as u64;
            read > OTHER_CODE_READ_BYTES || names(&bytes, name)
        })
    }

    /// Every definition whose name starts with `name`, from the outlines of
    /// the code files of `target`, and the files among them not read.
    fn definitions(
        &self,
        repo: &Repo,
        name: &str,
        target: Option<&str>,
    ) -> Result<(Vec<Definition>, Unsearched)> {
        self.definitions_among(repo, name, scope::paths(repo, target)?)
    }

    /// Every definition whose name starts with `name`, from the outlines of
    /// the code files among `paths`, through the same cache, and those of
    /// them too large to outline or unreadable; a document is not opened.
    fn definitions_among(
        &self,
        repo: &Repo,
        name: &str,
        paths: Vec<String>,
    ) -> Result<(Vec<Definition>, Unsearched)> {
        let code: Vec<String> = paths
            .into_iter()
            .filter(|path| self.outlines.defines(path))
            .collect();
        let found = self.outlines.each(repo, &code, |path, outline| {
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

/// Whether `bytes` hold `name` anywhere.
fn names(bytes: &[u8], name: &str) -> bool {
    bytes
        .windows(name.len())
        .any(|window| window == name.as_bytes())
}

/// The name asked for, without the spaces around it.
fn asked(name: &str) -> Result<&str> {
    match name.trim() {
        "" => bail!("give a name to look for"),
        name => Ok(name),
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
