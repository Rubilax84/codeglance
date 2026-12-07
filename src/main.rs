use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use codeglance::board::{self, Board, Seat};
use codeglance::cache::{FileCache, PRUNE_AGE};
use codeglance::embed::Embedder;
use codeglance::embed::{self, ModelLocation, SETUP};
use codeglance::hook;
use codeglance::lexical::DiskTerms;
use codeglance::recall::{self, Recall};
use codeglance::repo::{ONE_REPOSITORY, Root};
use codeglance::review::Review;
use codeglance::search::Search;
use codeglance::similar::{Changes, Similar};
use codeglance::vectors::DiskVectors;
use codeglance::{server, tools::Tools};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// The shape of a repository for an AI coding agent: projects, file maps,
/// outlines and definitions, read through git; and code found by what it does.
#[derive(Parser)]
#[command(name = "codeglance", version, about)]
struct Cli {
    /// The repository to look at, or a folder of repositories (default: the current directory).
    #[arg(long, global = true, value_name = "DIR")]
    repo: Option<PathBuf>,
    /// The Core ML embedding model (default: $CODEGLANCE_MODEL, then ~/.cache/codeglance/coreml/).
    #[arg(long, global = true, value_name = "MLPACKAGE")]
    model: Option<PathBuf>,
    /// The model's tokenizer.json (default: beside the model, then ~/.cache/codeglance/models/).
    #[arg(long, global = true, value_name = "FILE")]
    tokenizer: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the tools over MCP on stdio.
    Serve,
    /// List the projects (project.json files).
    Projects,
    /// One line per file of a project, directory or file.
    Map { target: String },
    /// The outline of one file with line ranges.
    File { path: String },
    /// Where a symbol is defined.
    Find {
        name: String,
        /// A project, alias or directory to search in.
        #[arg(long = "in", value_name = "TARGET")]
        target: Option<String>,
    },
    /// The source of a definition: its name, or Class.method.
    Read {
        name: String,
        /// A project, alias or directory to search in.
        #[arg(long = "in", value_name = "TARGET")]
        target: Option<String>,
    },
    /// Embed every file of the repository (or of a target) not embedded yet.
    Index { target: Option<String> },
    /// Find code by what it does.
    Search {
        query: String,
        /// A project, alias, directory or file to search in.
        #[arg(long, visible_alias = "in", value_name = "TARGET")]
        target: Option<String>,
    },
    /// For each function a change adds or rewrites, the 3 closest chunks
    /// elsewhere in the repository: is it a second implementation?
    #[command(
        override_usage = "codeglance similar --diff <REF>\n       codeglance similar <PATH>..."
    )]
    Similar {
        /// The functions touched between this git ref and the working tree.
        #[arg(
            long,
            value_name = "REF",
            conflicts_with = "paths",
            required_unless_present = "paths"
        )]
        diff: Option<String>,
        /// Every function of these files or directories (a file outside
        /// any git repository is read as it is, to try a snippet).
        paths: Vec<String>,
    },
    /// For each definition a change since a git ref adds or rewrites: where
    /// it is used and which tests name it.
    Review {
        /// The git ref the change is measured from: a branch, a tag, a commit.
        #[arg(long, value_name = "REF")]
        diff: String,
        /// Exit with status 2 when a type the change grows is past a limit
        /// (methods, fields, deps), each named on stderr: a gate for CI.
        #[arg(long)]
        strict: bool,
    },
    /// How the latest sessions of the project in the current directory (and
    /// their subagents) looked things up: codeglance, grep, a language
    /// server, files read whole or by range; with --config-dir, the sessions
    /// of the latest days in that configuration. Only counts are printed.
    Stats {
        /// How many of the project's latest sessions to count.
        #[arg(
            long,
            value_name = "COUNT",
            default_value_t = recall::LATEST_SESSIONS,
            conflicts_with = "config_dir",
            value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(1..)
        )]
        sessions: usize,
        /// Count every project's sessions in this Claude Code configuration
        /// directory (what CLAUDE_CONFIG_DIR names) instead.
        #[arg(long, value_name = "DIR")]
        config_dir: Option<PathBuf>,
        /// With --config-dir: the sessions written in this many latest days.
        #[arg(
            long,
            value_name = "N",
            default_value_t = STATS_DAYS,
            requires = "config_dir",
            value_parser = clap::builder::RangedU64ValueParser::<u64>::new().range(1..)
        )]
        days: u64,
        /// All the sessions together as one JSON object.
        #[arg(long)]
        json: bool,
    },
    /// The board the agents in this repository share: who is here, which
    /// files are claimed, what was noted in the latest day.
    Board {
        /// Your name on the board, for agents without the MCP server.
        #[arg(long = "as", value_name = "NAME", default_value = CLI_SEAT)]
        name: String,
    },
    /// Leave a note on the board for the other agents.
    Note {
        text: String,
        #[arg(long = "as", value_name = "NAME", default_value = CLI_SEAT)]
        name: String,
    },
    /// Claim files (or a task by name) on the board while you change them.
    Claim {
        #[arg(required = true)]
        files: Vec<String>,
        /// Why, in a few words.
        #[arg(long, default_value = "")]
        why: String,
        /// How long the claim holds (default 120, at most 480).
        #[arg(long)]
        minutes: Option<u64>,
        #[arg(long = "as", value_name = "NAME", default_value = CLI_SEAT)]
        name: String,
    },
    /// Release your claims of these files, of all of them when none is named.
    Release {
        files: Vec<String>,
        #[arg(long = "as", value_name = "NAME", default_value = CLI_SEAT)]
        name: String,
    },
    /// Download the semantic search model once (macOS, 252 MB): checked
    /// against its pinned checksum, unpacked into ~/.cache/codeglance/coreml.
    Model,
    /// Claude Code and Codex hooks (the event on stdin): PreToolUse refuses
    /// reading a long source file whole, pointing to its outline; the board
    /// comes to the session, with word of others' claims on a file it
    /// changed; after a compaction the entries the work in flight needs.
    Hook,
    /// Search Claude Code session transcripts for what a compaction left
    /// out of the context, or an earlier session did: a command, a path, a
    /// number, a decision. Without --transcript, the latest sessions of the
    /// project in the current directory ($CLAUDE_CONFIG_DIR, else ~/.claude).
    Recall {
        /// What you are looking for, in words or by a name it contains.
        #[arg(required_unless_present = "show")]
        query: Option<String>,
        /// One session's transcript (a .jsonl under <config>/projects/).
        #[arg(long, value_name = "JSONL")]
        transcript: Option<PathBuf>,
        /// Print these entries of the --transcript whole instead of searching.
        #[arg(
            long,
            value_name = "NUMBER",
            num_args = 1..,
            conflicts_with = "query",
            requires = "transcript"
        )]
        show: Vec<usize>,
        /// Without --transcript: how many of the project's latest sessions are
        /// read whatever the time; older ones never indexed are read while time lasts.
        #[arg(
            long,
            value_name = "COUNT",
            default_value_t = recall::LATEST_SESSIONS,
            conflicts_with = "transcript",
            value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(1..)
        )]
        sessions: usize,
        /// How many entries to list.
        #[arg(long, default_value_t = recall::TOP)]
        limit: usize,
    },
}

/// How many latest days `stats --config-dir` counts when not told.
const STATS_DAYS: u64 = 7;
const SECONDS_A_DAY: u64 = 24 * 60 * 60;

/// The name the command line writes on the board under when none is given.
const CLI_SEAT: &str = "cli";

/// How long one recall from the command line may read sessions it never
/// indexed; the rest wait for the next one.
const RECALL_BUDGET: Duration = Duration::from_secs(10);

/// The model goes under the home directory, in the folder it is looked for.
const HOME_ENV: &str = "HOME";

fn main() {
    let cli = Cli::parse();
    let result = match &cli.command {
        Command::Hook => {
            hook();
            Ok(())
        }
        Command::Model => model(),
        Command::Recall {
            query,
            transcript,
            show,
            sessions,
            limit,
        } => recall(
            &cli,
            query.as_deref(),
            transcript.as_deref(),
            show,
            *sessions,
            *limit,
        ),
        Command::Stats {
            sessions,
            config_dir,
            days,
            json,
        } => stats(&cli, *sessions, config_dir.as_deref(), *days, *json),
        _ => run(cli),
    };
    if let Err(error) = result {
        eprintln!("codeglance: {error:#}");
        std::process::exit(1);
    }
}

/// The embedding model, when it is set up and this platform runs it.
fn block_on(serving: impl std::future::Future<Output = Result<()>>) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(serving)
}

fn embedder(model: &Option<PathBuf>, tokenizer: &Option<PathBuf>) -> Option<Arc<dyn Embedder>> {
    ModelLocation::find(model.clone(), tokenizer.clone())
        .and_then(embed::open)
        .map(Arc::from)
}

/// The model in the default folder, downloaded when it is not there yet.
fn model() -> Result<()> {
    if !cfg!(target_os = "macos") {
        anyhow::bail!("semantic search runs the model on Core ML, which is macOS only");
    }
    let home =
        std::env::var_os(HOME_ENV).context("HOME is not set: no folder to put the model in")?;
    let outcome = embed::fetch::install(&embed::fetch::Package::coderankembed(), home.as_ref())?;
    let (said, location) = match outcome {
        embed::fetch::Outcome::Present(location) => ("already there", location),
        embed::fetch::Outcome::Installed(location) => ("installed", location),
    };
    println!("model {said}: {}", location.model.display());
    Ok(())
}

/// Always exits 0: a hook that fails must leave Claude Code alone, never
/// block an agent's work, so unreadable input is simply no answer.
fn hook() {
    let mut input = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
    let Ok(event) = serde_json::from_str(&input) else {
        return;
    };
    if let Some(answer) = hook::answer(&event) {
        println!("{answer}");
    }
}

fn recall(
    cli: &Cli,
    query: Option<&str>,
    transcript: Option<&std::path::Path>,
    show: &[usize],
    sessions: usize,
    limit: usize,
) -> Result<()> {
    eprintln!(
        "codeglance recall moves to envai recall in the next release \
         (brew install rubilax84/tap/envai)."
    );
    let recall = Recall::standard();
    let answer = match (query, transcript) {
        (Some(query), Some(transcript)) => recall.search(transcript, query, limit)?,
        (None, Some(transcript)) => recall.show(transcript, show)?,
        (Some(query), None) => recall.search_project(
            &latest_sessions(cli, usize::MAX)?,
            sessions,
            query,
            limit,
            RECALL_BUDGET,
        )?,
        (None, None) => unreachable!("clap asks for a query or --show with --transcript"),
    };
    println!("{answer}");
    Ok(())
}

/// The latest `sessions` of the project, or with `config_dir` every
/// session written there in the latest `days`; as text, or as JSON.
fn stats(
    cli: &Cli,
    sessions: usize,
    config_dir: Option<&std::path::Path>,
    days: u64,
    json: bool,
) -> Result<()> {
    let paths = match config_dir {
        Some(config) => {
            let window = Duration::from_secs(days.saturating_mul(SECONDS_A_DAY));
            let since = SystemTime::now()
                .checked_sub(window)
                .unwrap_or(SystemTime::UNIX_EPOCH);
            recall::project::transcripts_since(config, since)?
        }
        None => latest_sessions(cli, sessions)?,
    };
    let report = match json {
        true => codeglance::stats::report_json(&paths),
        false => codeglance::stats::report(&paths),
    };
    println!("{report}");
    Ok(())
}

/// The latest transcripts of the project `--repo` names, or the current
/// directory is in.
fn latest_sessions(cli: &Cli, sessions: usize) -> Result<Vec<PathBuf>> {
    let config = recall::project::config_dir().context(NO_CONFIG)?;
    let dir = match &cli.repo {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()?,
    };
    recall::project::latest_transcripts(&config, &dir, sessions)
}

/// Neither `$CLAUDE_CONFIG_DIR` nor `$HOME` is set.
const NO_CONFIG: &str =
    "no Claude Code configuration: set CLAUDE_CONFIG_DIR or HOME, or pass --transcript";

fn run(cli: Cli) -> Result<()> {
    let start = match cli.repo {
        Some(dir) => dir,
        None => std::env::current_dir()?,
    };
    // A server lives as long as its session, and a session that never
    // compacts would otherwise never tidy the sessions' folders.
    if let (Command::Serve, Some(sessions)) = (&cli.command, recall::sessions_dir()) {
        recall::tidy(&sessions);
    }
    let root = match (Root::find(&start), &cli.command) {
        (Ok(root), _) => root,
        // An agent started outside every repository still gets its tools,
        // and each of them says why it has nothing to answer.
        (Err(_), Command::Serve) => {
            return block_on(server::serve(Tools::nowhere(start), None, None, None));
        }
        (Err(error), _) => return Err(error),
    };
    let (model, tokenizer) = (cli.model, cli.tokenizer);
    let embedder = || embedder(&model, &tokenizer);
    let search = || embedder().map(|embedder| Search::standard(&root, embedder));
    let answer = match cli.command {
        Command::Serve => {
            FileCache::new(root.dir()).prune(PRUNE_AGE);
            DiskVectors::new(root.dir()).prune(PRUNE_AGE);
            DiskTerms::new(root.dir()).prune(PRUNE_AGE);
            let review = root
                .repository()
                .map(|repository| Review::standard(repository.to_path_buf()));
            return block_on(server::serve(
                Tools::standard(&root),
                search(),
                Some(root.dir()),
                review,
            ));
        }
        Command::Hook | Command::Model | Command::Recall { .. } | Command::Stats { .. } => {
            unreachable!("main runs these before looking for a repository")
        }
        Command::Projects => Tools::standard(&root).list_projects()?,
        Command::Map { target } => Tools::standard(&root).map_project(&target)?,
        Command::File { path } => Tools::standard(&root).map_file(&path)?,
        Command::Find { name, target } => {
            Tools::standard(&root).find_symbol(&name, target.as_deref())?
        }
        Command::Read { name, target } => {
            Tools::standard(&root).read_symbol(&name, target.as_deref())?
        }
        Command::Index { target } => index(&search().context(SETUP)?, target.as_deref())?,
        Command::Search { query, target } => {
            search().context(SETUP)?.search(&query, target.as_deref())?
        }
        Command::Review { diff, strict } => return review(&root, &diff, strict),
        Command::Board { name } => seat(&root, &name)?.look(board::now()),
        Command::Note { text, name } => seat(&root, &name)?.note(&text, board::now())?,
        Command::Claim {
            files,
            why,
            minutes,
            name,
        } => seat(&root, &name)?.claim(&files, &why, minutes, board::now())?,
        Command::Release { files, name } => seat(&root, &name)?.release(&files, board::now())?,
        Command::Similar { diff, paths } => {
            let changes = match diff {
                Some(reference) => Changes::Since(reference),
                None => Changes::Files(paths),
            };
            let repository = root.repository().context(ONE_REPOSITORY)?;
            let embedder = embedder().context(SETUP)?;
            Similar::standard(repository.to_path_buf(), embedder).similar(&changes)?
        }
    };
    println!("{answer}");
    Ok(())
}

/// `review --strict` exits with this when a type the change grows is past
/// a limit; 1 stays an error, so a gate tells the two apart.
const PAST_A_LIMIT: i32 = 2;

/// The review on stdout; with `strict`, each limit a grown type is past on
/// stderr, and the exit status says so.
fn review(root: &Root, reference: &str, strict: bool) -> Result<()> {
    let repository = root.repository().context(ONE_REPOSITORY)?;
    let verdict = Review::standard(repository.to_path_buf()).verdict(reference)?;
    println!("{}", verdict.text);
    if strict && !verdict.breaches.is_empty() {
        for breach in &verdict.breaches {
            eprintln!("{breach}");
        }
        std::io::stdout().flush()?;
        std::process::exit(PAST_A_LIMIT);
    }
    Ok(())
}

/// A seat at the board of `root` under `name`, held by no process.
fn seat(root: &Root, name: &str) -> Result<Seat> {
    let name = name.trim();
    anyhow::ensure!(
        !name.is_empty() && name.chars().count() <= SEAT_NAME_CHARS && !name.contains(['\n', '"']),
        "a name on the board is one line of at most {SEAT_NAME_CHARS} characters, without quotes"
    );
    let boards = Board::boards_dir().context("no board without a home directory: set HOME")?;
    let board = Board::new(&boards, root.dir());
    anyhow::ensure!(
        !board.is_running_seat(name),
        "`{name}` is the seat of an agent at the board now: give a name of your own"
    );
    Ok(Seat::named(board, root.dir().to_path_buf(), name))
}

/// The longest name the command line takes for the board.
const SEAT_NAME_CHARS: usize = 40;

/// Progress on stderr, about a hundred updates whatever the size.
fn index(search: &Search, target: Option<&str>) -> Result<String> {
    let started = Instant::now();
    let mut stderr = std::io::stderr();
    let mut progress = |done: usize, total: usize| {
        if done == total || done.is_multiple_of((total / 100).max(1)) {
            let _ = write!(stderr, "\rindexing {done}/{total} files");
            let _ = stderr.flush();
        }
    };
    let report = search.index(target, &mut progress)?;
    eprintln!();
    Ok(format!(
        "{} files, {} chunks ({} files embedded now) in {:.1} s",
        report.files,
        report.chunks,
        report.embedded,
        started.elapsed().as_secs_f64()
    ))
}
