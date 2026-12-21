//! The commands that look at a repository: found from `--repo` or the
//! current directory, then answered by the tools, the search, the review
//! or the board.

use super::args::{Cli, Command};
use super::here::Here;
use super::model::{embedder, required};
use anyhow::{Context, Result};
use codeglance::board::{self, Board, Seat};
use codeglance::cache::{FileCache, PRUNE_AGE};
use codeglance::cache_dir::{caches_dir, prune_abandoned};
use codeglance::fit::fit;
use codeglance::lexical::DiskTerms;
use codeglance::regions::DiskRegions;
use codeglance::repo::{ONE_REPOSITORY, Root};
use codeglance::review::{self, Review, pull_request};
use codeglance::search::{Search, progress::index_on_stderr};
use codeglance::sessions;
use codeglance::several::Answered;
use codeglance::similar::{Changes, Similar};
use codeglance::vectors::DiskVectors;
use codeglance::{
    server,
    tools::{self, Tools},
};
use std::io::Write;

fn block_on(serving: impl std::future::Future<Output = Result<()>>) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(serving)
}

pub fn run(cli: Cli) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let start = cli.repo.unwrap_or_else(|| cwd.clone());
    // A server lives as long as its session, and a session that never
    // compacts would otherwise never tidy the sessions' folders.
    if let (Command::Serve, Some(sessions)) = (&cli.command, sessions::sessions_dir()) {
        sessions::tidy(&sessions);
    }
    let root = match (Root::find(&start), &cli.command) {
        (Ok(root), _) => root,
        // An agent started outside every repository still gets its tools,
        // and each of them says why it has nothing to answer.
        (Err(_), Command::Serve) => {
            return block_on(server::serve(Tools::nowhere(start), None, None, None, None));
        }
        (Err(error), Command::File { path, compact }) => {
            let outline = if *compact {
                tools::outline_alone_compact(&start.join(path))
            } else {
                tools::outline_alone(&start.join(path))
            };
            println!("{}", fit(&outline.ok_or(error)??));
            return Ok(());
        }
        (Err(error), _) => return Err(error),
    };
    let here = Here::new(&cwd, root.dir());
    let target = |given: Option<String>| given.map(|given| here.target(&given));
    let (model, tokenizer) = (cli.model, cli.tokenizer);
    let required = || required(&model, &tokenizer);
    let search = || required().map(|embedder| Search::standard(&root, embedder));
    let answer = match cli.command {
        Command::Serve => {
            let cache = root.cache();
            cache.prune_daily(|| {
                FileCache::new(&cache).prune(PRUNE_AGE);
                DiskVectors::new(&cache).prune(PRUNE_AGE);
                let shared = root.shared_cache();
                if shared.path() != cache.path() {
                    DiskVectors::new(&shared).prune(PRUNE_AGE);
                }
                DiskTerms::new(&cache).prune(PRUNE_AGE);
                DiskRegions::new(&cache).prune(PRUNE_AGE);
            });
            if let Some(caches) = caches_dir() {
                prune_abandoned(&caches, PRUNE_AGE);
            }
            let review = root
                .repository()
                .map(|repository| Review::standard(repository.to_path_buf()));
            let embedder = embedder(&model, &tokenizer);
            let search = super::model::server_search(&root, embedder.clone());
            return block_on(server::serve(
                Tools::standard(&root),
                search,
                embedder,
                Some(root.dir()),
                review,
            ));
        }
        Command::Hook { .. }
        | Command::Context
        | Command::Model
        | Command::Doctor { .. }
        | Command::AgyAllow { .. }
        | Command::Instructions { .. }
        | Command::Skill
        | Command::Grammar { .. }
        | Command::Eval { .. }
        | Command::Stats { .. }
        | Command::Recall { .. } => {
            unreachable!("main runs these before looking for a repository")
        }
        Command::Projects => Tools::standard(&root).list_projects()?,
        Command::Dead { target: given } => {
            Tools::standard(&root).dead_code(target(given).as_deref())?
        }
        Command::Map {
            target,
            budget,
            architecture,
        } => Tools::standard(&root).project_view(
            &here.target(&target),
            budget.map(|b| b as usize),
            architecture,
        )?,
        Command::File { path, compact } => {
            let tools = Tools::standard(&root);
            if compact {
                tools::map_file_compact(&tools, &here.path(&path))?
            } else {
                tools.map_file(&here.path(&path))?
            }
        }
        Command::Find {
            names,
            target: given,
        } => {
            let tools = Tools::standard(&root);
            return exit_with(tools.find_answered(names, target(given).as_deref())?);
        }
        Command::Read {
            reuse,
            seen,
            names,
            target: given,
        } => {
            let tools = Tools::standard(&root);
            return exit_with(tools.read_reusing(
                names,
                target(given).as_deref(),
                (reuse || !seen.is_empty()).then_some(&seen),
            )?);
        }
        Command::Uses {
            impact,
            names,
            depth,
            compact,
        } => {
            let repository = root.repository().context(ONE_REPOSITORY)?;
            let review = Review::standard(repository.to_path_buf());
            let answered = if impact {
                review.impact_of(names, depth, compact)?
            } else if compact {
                review::uses_of_compact(&review, names, depth)?
            } else {
                review.uses_of(names, depth)?
            };
            return exit_with(answered);
        }
        Command::Index { target: given } => index_on_stderr(&search()?, target(given).as_deref())?,
        Command::Search {
            task,
            depth,
            seen,
            query,
            context,
            target: given,
        } => {
            let target = target(given);
            if task {
                search()?.task(&query, target.as_deref(), depth.unwrap_or(3), &seen)?
            } else if context {
                search()?.context_at(&query, target.as_deref(), depth.unwrap_or(3), &seen)?
            } else {
                search()?.search(&query, target.as_deref())?
            }
        }
        Command::Review {
            completeness,
            diff,
            pr,
            strict,
            depth,
            compact,
            impact,
        } => {
            return review(
                &root,
                diff,
                pr,
                strict,
                depth,
                compact,
                if completeness {
                    ReviewMode::Completeness
                } else if impact {
                    ReviewMode::Impact
                } else {
                    ReviewMode::Standard
                },
            );
        }
        Command::Board { name } => seat(&root, &name.resolve())?.look(board::now()),
        Command::Note { text, name } => seat(&root, &name.resolve())?.note(&text, board::now())?,
        Command::Claim {
            files,
            why,
            minutes,
            name,
        } => seat(&root, &name.resolve())?.claims().claim(
            &here.claims(&files),
            &why,
            minutes,
            board::now(),
        )?,
        Command::Release { files, name } => seat(&root, &name.resolve())?
            .claims()
            .release(&here.claims(&files), board::now())?,
        Command::Similar { diff, paths } => {
            let changes = match diff {
                Some(reference) => Changes::Since(reference),
                None => Changes::Files(paths.iter().map(|path| here.path(path)).collect()),
            };
            let repository = root.repository().context(ONE_REPOSITORY)?;
            let embedder = required()?;
            Similar::standard(repository.to_path_buf(), embedder).similar(&changes)?
        }
    };
    println!("{}", fit(&answer));
    Ok(())
}

/// The answer on stdout, then the exit status its names came to (`several`):
/// 0 an answer, 3 an ambiguous name, 4 nothing found; 1 stays an error.
fn exit_with(answered: Answered) -> Result<()> {
    println!("{}", fit(&answered.text));
    let code = answered.status.exit_code();
    if code != 0 {
        std::io::stdout().flush()?;
        std::process::exit(code);
    }
    Ok(())
}

/// `review --strict` exits with this when a type the change grows is past
/// a limit; 1 stays an error, so a gate tells the two apart.
const PAST_A_LIMIT: i32 = 2;

/// The review on stdout, callers followed `depth` levels up; with
/// `strict`, each limit a grown type is past on stderr, and the exit
/// status says so.
enum ReviewMode {
    Standard,
    Impact,
    Completeness,
}

fn review(
    root: &Root,
    diff: Option<String>,
    pr: Option<u32>,
    strict: bool,
    depth: usize,
    compact: bool,
    mode: ReviewMode,
) -> Result<()> {
    let repository = root.repository().context(ONE_REPOSITORY)?;
    let reference = match (diff, pr) {
        (Some(reference), _) => reference,
        (None, Some(number)) => pull_request::checked_out(repository, number)?,
        (None, None) => unreachable!("clap requires --diff or --pr"),
    };
    let review = Review::standard(repository.to_path_buf());
    let verdict = if matches!(mode, ReviewMode::Completeness) {
        review.completeness(&reference, depth, compact)?
    } else if matches!(mode, ReviewMode::Impact) {
        review.impact(&reference, depth, compact)?
    } else if compact {
        review::verdict_at_compact(&review, &reference, depth)?
    } else {
        review.verdict_at(&reference, depth)?
    };
    println!("{}", fit(&verdict.text));
    if strict && !verdict.breaches.is_empty() {
        for breach in &verdict.breaches {
            eprintln!("{breach}");
        }
        std::io::stdout().flush()?;
        std::process::exit(PAST_A_LIMIT);
    }
    Ok(())
}

/// A seat at the board of `root` under `name`, held by no process, in the
/// session of the Codex that runs the command, if one does.
fn seat(root: &Root, name: &str) -> Result<Seat> {
    let name = name.trim();
    anyhow::ensure!(
        !name.is_empty() && name.chars().count() <= SEAT_NAME_CHARS && !name.contains(['\n', '"']),
        "a name on the board is one line of at most {SEAT_NAME_CHARS} characters, without quotes"
    );
    let boards = Board::boards_dir()
        .context("no board without a home directory: set HOME to an absolute path")?;
    let board = Board::new(&boards, root.dir());
    anyhow::ensure!(
        !board.marks().is_running_seat(name),
        "`{name}` is the seat of an agent at the board now: give a name of your own"
    );
    let codex = sessions::codex_env::running_session(|var| std::env::var_os(var));
    Ok(Seat::named(board, root.dir().to_path_buf(), name).in_session(codex.as_deref()))
}

/// The longest name the command line takes for the board.
const SEAT_NAME_CHARS: usize = 40;
