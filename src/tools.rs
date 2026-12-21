//! The structural questions codeglance answers, the same for the CLI
//! and MCP; semantic search is `search::Search`.
//! Each call scans git again, so an edit made a second ago is seen.

use crate::body::{Body, READ_MAX};
use crate::cache::{FileCache, MemoryCache, Remembered};
use crate::dead;
use crate::find;
use crate::lookup::{self, Exact};
use crate::named::Naming;
use crate::nx;
use crate::outline::Outliners;
use crate::outlines::Outlines;
use crate::ranked;
use crate::render::{self, MAX_LINES};
use crate::repo::git::CALL_LIMIT;
use crate::repo::{LoneFile, NoRepository, Repo, RepoSource, Root, Target};
use crate::scope::{self, Scope};
use crate::several::{self, Answer, Answered, Names};
use crate::shown::echoed;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Delivery {
    pub ids: Vec<String>,
    pub paths: Vec<String>,
    pub task: bool,
}

pub struct Tools {
    architecture: std::sync::Mutex<crate::named::Architecture>,
    source: Box<dyn RepoSource>,
    outlines: Outlines,
}

impl Tools {
    pub fn new(source: Box<dyn RepoSource>, outlines: Outlines) -> Tools {
        Tools {
            source,
            outlines,
            architecture: Default::default(),
        }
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
        self.project_view(target, budget, false)
    }

    pub fn project_view(
        &self,
        target: &str,
        budget: Option<usize>,
        architecture: bool,
    ) -> Result<String> {
        let budget = if architecture {
            Some(budget.unwrap_or(800))
        } else {
            budget
        };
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
                let exports = ranked::exported_names(&rows);
                if architecture {
                    let mut cache = self.architecture.lock().unwrap_or_else(|e| e.into_inner());
                    let naming = cache.refresh(&repo, &self.outlines, &exports)?;
                    ranked::architecture::render(&ranked::rank(&rows, naming), naming, budget)
                } else {
                    let naming = Naming::find(&repo, &self.outlines, &exports)?;
                    ranked::fitted(&scope, &ranked::rank(&rows, &naming), budget)
                }
            }
        })
    }

    /// The definitions of `target` nothing seems to use (`dead`).
    pub fn dead_code(&self, target: Option<&str>) -> Result<String> {
        let repo = self.scan()?;
        Ok(dead::render(&dead::unused(&repo, &self.outlines, target)?))
    }

    pub fn map_file(&self, path: &str) -> Result<String> {
        map_file_with(self, path, false)
    }

    /// Where each name in `names` is defined: a string split at spaces and
    /// commas, a list's elements each whole (`several::Names`).
    pub fn find_symbol(&self, names: impl Into<Names>, target: Option<&str>) -> Result<String> {
        Ok(self.find_answered(names, target)?.text)
    }

    /// `find_symbol` with its status: one definition of the name
    /// answers, several are ambiguous, none is missing.
    pub fn find_answered(&self, names: impl Into<Names>, target: Option<&str>) -> Result<Answered> {
        let repo = self.scan()?;
        let code = lookup::code_files(&self.outlines, &repo, target)?;
        several::answer(&names.into(), |name| {
            let (found, unsearched) = lookup::definitions(&self.outlines, &repo, name, &code)?;
            let named: Vec<_> = found
                .iter()
                .filter(|d| d.name.eq_ignore_ascii_case(name))
                .cloned()
                .collect();
            let (kept, total) = find::rank(name, found);
            let answer = render::definitions(name, &kept, total);
            let text = match total {
                0 => unsearched.after_nothing_found(answer),
                _ => unsearched.after(answer),
            };
            Ok(Answer::with(text, lookup::status_of(&named)))
        })
    }

    /// The source of the definitions named exactly `name`, or `Class.method`;
    /// with none of that name, the ones that start with it, as find_symbol
    /// lists them. Several names at once as `several::Names` takes them.
    pub fn read_symbol(&self, names: impl Into<Names>, target: Option<&str>) -> Result<String> {
        Ok(self.read_answered(names, target)?.text)
    }

    /// `read_symbol` with its status.
    pub fn read_answered(&self, names: impl Into<Names>, target: Option<&str>) -> Result<Answered> {
        self.read_reusing(names, target, None)
    }

    pub fn read_reusing(
        &self,
        names: impl Into<Names>,
        target: Option<&str>,
        seen: Option<&[String]>,
    ) -> Result<Answered> {
        self.read_tracking(names, target, seen, false)
            .map(|(a, _)| a)
    }

    pub(crate) fn read_tracking(
        &self,
        names: impl Into<Names>,
        target: Option<&str>,
        seen: Option<&[String]>,
        automatic: bool,
    ) -> Result<(Answered, Delivery)> {
        let repo = self.scan()?;
        let code = lookup::code_files(&self.outlines, &repo, target)?;
        let mut issued = Delivery::default();
        let answer = several::answer(&names.into(), |name| {
            self.read_one(&repo, name, &code, seen, automatic, &mut issued)
        })?;
        // A batch can have been cut at a name or line limit.
        if answer.status != crate::several::Status::Answered {
            issued.ids.clear();
        }
        Ok((answer, issued))
    }

    /// `read_symbol` of one name in `repo`, scanned already, among `code`.
    fn read_one(
        &self,
        repo: &Repo,
        asked: &str,
        code: &[String],
        seen: Option<&[String]>,
        automatic: bool,
        issued: &mut Delivery,
    ) -> Result<Answer> {
        let exact = lookup::exact(&self.outlines, repo, asked, code)?;
        let status = exact.status();
        let (mut exact, total, unsearched) = match exact {
            Exact::None(answer) => return Ok(answer),
            Exact::Some {
                kept,
                total,
                unsearched,
            } => (kept, total, unsearched),
        };
        let hidden = exact.split_off(READ_MAX.min(exact.len()));
        let mut receipts = Vec::new();
        let mut bodies = Vec::new();
        for definition in exact {
            let source = repo.read(&definition.path)?;
            issued.paths.push(definition.path.clone());
            let body = Body::cut(definition, &source);
            if seen.is_some() {
                receipts.push(body.receipt(&source, false));
            }
            bodies.push(body);
        }
        if automatic {
            issued.ids.extend(
                receipts
                    .iter()
                    .filter(|id| !seen.unwrap_or_default().contains(id))
                    .cloned(),
            );
        }
        let left = total - bodies.len();
        Ok(Answer::with(
            unsearched.after(render::bodies_with_receipts(
                &bodies,
                &hidden,
                left,
                &receipts,
                seen.unwrap_or_default(),
                !automatic,
            )),
            status,
        ))
    }

    /// The repository as git has it now, for questions asked of it
    /// together.
    pub fn scan(&self) -> Result<Repo> {
        self.source.scan()
    }
}

/// Compact variant of [`Tools::map_file`].
pub fn map_file_compact(tools: &Tools, path: &str) -> Result<String> {
    map_file_with(tools, path, true)
}

fn map_file_with(tools: &Tools, path: &str, compact: bool) -> Result<String> {
    let repo = tools.scan()?;
    match repo.resolve(path)? {
        Target::File(path) => {
            let parsed = tools.outlines.of(&repo, &path)?;
            let outline = if compact {
                render::file_outline_compact(&parsed)
            } else {
                render::file_outline(&parsed)
            };
            Ok(match tools.outlines.missing(&path) {
                Some(missing) => format!("{outline}\n{missing}"),
                None => outline,
            })
        }
        Target::Dir(_) => bail!("`{}` is a directory: map_project shows it", echoed(path)),
    }
}

/// Outlines kept only as long as the tools live, for every language.
fn kept_in_memory() -> Outlines {
    Outlines::new(Box::<MemoryCache>::default(), Outliners::standard())
}

/// The outline of `file` outside every repository, the file read alone
/// and nothing kept on disk; `None` when it is not a regular file.
pub fn outline_alone(file: &Path) -> Option<Result<String>> {
    outline_alone_with(file, false)
}

/// Compact outline of `file` outside every repository.
pub fn outline_alone_compact(file: &Path) -> Option<Result<String>> {
    outline_alone_with(file, true)
}

fn outline_alone_with(file: &Path, compact: bool) -> Option<Result<String>> {
    let lone = LoneFile::at(file)?;
    let name = lone.name().to_owned();
    Some(map_file_with(
        &Tools::new(Box::new(lone), kept_in_memory()),
        &name,
        compact,
    ))
}
