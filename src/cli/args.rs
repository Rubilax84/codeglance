//! What the command line says: the options every command takes and the
//! commands, as clap reads them.

use crate::eval::question::Splits;
use crate::git_hook::AS_ENV;
use crate::{grammar, review};
use clap::{ArgGroup, Args, Parser, Subcommand};
use std::ffi::OsString;
use std::path::PathBuf;

/// The shape of a repository for an AI coding agent: projects, file maps,
/// outlines and definitions, read through git; and code found by what it does.
#[derive(Parser)]
#[command(name = "codeglance", version, about)]
pub struct Cli {
    /// The repository to look at, or a folder of repositories (default: the current directory).
    #[arg(long, global = true, value_name = "DIR")]
    pub repo: Option<PathBuf>,
    /// The Core ML embedding model (default: $CODEGLANCE_MODEL, then ~/.cache/codeglance/coreml/).
    #[arg(long, global = true, value_name = "MLPACKAGE")]
    pub model: Option<PathBuf>,
    /// The model's tokenizer.json (default: beside the model, then ~/.cache/codeglance/models/).
    #[arg(long, global = true, value_name = "FILE")]
    pub tokenizer: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}

/// What `find`, `read` and `uses` say in their exit status, for a script.
const EXIT_CODES: &str = "Exit status:\n  0  every name has one definition (a type's impl blocks count as one)\n  \
3  a name has several definitions (all are listed)\n  \
4  a name has none, or a name of several was not looked up\n  \
1  an error, also the lookup of one name of several\n\
With several names the worst of them is the status: 1, else 3, else 4, else 0.";

#[derive(Subcommand)]
pub enum Command {
    /// Print a short navigation guide for an agent. Does not edit settings.
    Instructions {
        #[arg(long, value_enum)]
        agent: Agent,
    },
    /// Preview optional prompt context for a task on stdin. Requires an indexed repository.
    Context,
    /// Serve the tools over MCP on stdio.
    Serve,
    /// List the projects (project.json files).
    Projects,
    /// One line per file of a project, directory or file.
    Map {
        target: String,
        /// Group files by directory and show likely dependencies and entry points.
        #[arg(long)]
        architecture: bool,
        /// Fit the map in about N tokens: the files and definitions other
        /// files name most come first, the rest is counted.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u64).range(1..))]
        budget: Option<u64>,
    },
    /// The outline of one file with line ranges.
    File {
        path: String,
        /// Shorter outline lines preserving line ranges, visibility, kind and exact name.
        #[arg(long)]
        compact: bool,
    },
    /// Definitions no other file names and their own file only declares:
    /// by name, approximate (of the whole repository without a target).
    Dead { target: Option<String> },
    /// Where symbols are defined: `find A B C`, several names in one call.
    #[command(after_help = EXIT_CODES)]
    Find {
        #[arg(required = true, value_name = "NAME")]
        names: Vec<String>,
        /// A project, alias or directory to search in.
        #[arg(long = "in", value_name = "TARGET")]
        target: Option<String>,
    },
    /// The source of definitions: `read A Cart.add`, several names in one call.
    #[command(after_help = EXIT_CODES)]
    Read {
        /// Return a receipt for each body for use with --seen.
        #[arg(long)]
        reuse: bool,
        /// Omit unchanged bodies matching these receipts. Repeat for several.
        #[arg(long)]
        seen: Vec<String>,
        #[arg(required = true, value_name = "NAME")]
        names: Vec<String>,
        /// A project, alias, directory or file to search in.
        #[arg(long = "in", value_name = "TARGET")]
        target: Option<String>,
    },
    /// Who uses a definition: where, its callers up to 5 levels, the tests
    /// that name it. By name, so a common name gathers other types' calls.
    #[command(after_help = EXIT_CODES)]
    Uses {
        /// Preview affected source files, callers and prioritized tests before editing.
        #[arg(long)]
        impact: bool,
        /// Names or Class.method: `uses A B`, several in one call.
        #[arg(required = true, value_name = "NAME")]
        names: Vec<String>,
        /// How many levels of callers to follow (1: direct uses only).
        #[arg(
            long,
            value_name = "N",
            default_value_t = review::USES_DEPTH,
            default_value_if("impact", "true", "3"),
            value_parser = clap::builder::RangedU64ValueParser::<usize>::new()
                .range(1..=review::CHAIN_DEPTH_MAX as u64)
        )]
        depth: usize,
        /// Shorter output keeping paths, lines, kinds, exact names, warnings, totals and omissions.
        #[arg(long)]
        compact: bool,
    },
    /// Embed every file of the repository (or of a target) not embedded yet.
    Index { target: Option<String> },
    /// Find code by what it does.
    Search {
        /// Include bounded helper, type and test excerpts alongside search context.
        #[arg(long, group = "details")]
        task: bool,
        /// Levels of callers for --context (1 to 5, default 3).
        #[arg(
            long, requires = "details",
            value_parser = clap::builder::RangedU64ValueParser::<usize>::new()
                .range(1..=review::CHAIN_DEPTH_MAX as u64)
        )]
        depth: Option<usize>,
        /// Omit unchanged implementations matching a prior receipt.
        #[arg(long, requires = "details")]
        seen: Vec<String>,
        /// Include the top implementation, dependencies, uses and tests across the repository.
        #[arg(long, group = "details")]
        context: bool,
        /// Describe the behavior in English. Keep identifiers, paths and literals exact.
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
    /// For each definition a change since a git ref, or of the checked out
    /// pull request, adds or rewrites: where it is used and which tests name it.
    #[command(group(ArgGroup::new("since").required(true).args(["diff", "pr"])))]
    Review {
        /// Check unchanged caller sites, implementations and linked tests.
        #[arg(long, conflicts_with = "impact")]
        completeness: bool,
        /// The git ref the change is measured from: a branch, a tag, a commit.
        #[arg(long, value_name = "REF")]
        diff: Option<String>,
        /// The open pull request (GitHub) or merge request (GitLab) of this
        /// number, checked out here: measured from where its branch left its
        /// target. Asks `gh` or `glab`; fetches and checks out nothing.
        #[arg(
            long,
            value_name = "N",
            value_parser = clap::builder::RangedU64ValueParser::<u32>::new().range(1..)
        )]
        pr: Option<u32>,
        /// Prioritize test files and show paths through callers with file or import evidence.
        #[arg(long)]
        impact: bool,
        /// Exit with status 2 when a type the change grows is past a limit
        /// (methods, fields, deps), each named on stderr: a gate for CI.
        #[arg(long)]
        strict: bool,
        /// How many levels of callers to follow, by name, for the tests
        /// that reach a definition through them (1: direct uses only).
        #[arg(
            long,
            value_name = "N",
            default_value_t = review::CHAIN_DEPTH,
            value_parser = clap::builder::RangedU64ValueParser::<usize>::new()
                .range(1..=review::CHAIN_DEPTH_MAX as u64)
        )]
        depth: usize,
        /// Shorter output keeping paths, lines, kinds, exact names, warnings, totals and omissions.
        #[arg(long)]
        compact: bool,
    },
    /// How the latest sessions of the project in the current directory (and
    /// their subagents) looked things up: codeglance, grep, a language
    /// server, files read whole or by range; with --config-dir alone, what
    /// the sessions of every project of that configuration wrote in the
    /// latest days. The profile read is the one the agent here gets
    /// (--config-dir, CLAUDE_CONFIG_DIR, envai's, else ~/.claude), named on
    /// the first line, and Codex's sessions of the project beside it
    /// (CODEX_HOME, else ~/.codex), each marked by its agent. Also the prompt-cache cost
    /// of each session, in input-token equivalents (not dollars: input x1,
    /// 5m cache write x1.25, 1h write x2, read x0.1, output x5), and the
    /// responses that rebuilt the cache. Only counts are printed.
    Stats {
        /// Report navigation, coordination and ambiguous searches as JSON. With --json, add them to the full report.
        #[arg(long)]
        adoption: bool,
        /// How many of the project's latest sessions to count (default 10);
        /// with --config-dir, of the project's sessions in that profile.
        #[arg(
            long,
            value_name = "COUNT",
            conflicts_with = "days",
            value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(1..)
        )]
        sessions: Option<usize>,
        /// Read this Claude Code configuration directory (what
        /// CLAUDE_CONFIG_DIR names) or this Codex directory (what
        /// CODEX_HOME names, one holding sessions/) alone; without
        /// --sessions, every project's sessions in it.
        #[arg(long, value_name = "DIR")]
        config_dir: Option<PathBuf>,
        /// With --config-dir: what was written in this many latest days,
        /// each entry by its own time.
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
        /// Shorter text output: one line per session and scope with labeled counts and units.
        /// Ignored with --json or --adoption.
        #[arg(long)]
        compact: bool,
    },
    /// The board the agents in this repository share: who is here, which
    /// files are claimed, what was noted in the latest day.
    Board {
        #[command(flatten)]
        name: SeatName,
    },
    /// Leave a note on the board for the other agents.
    Note {
        text: String,
        #[command(flatten)]
        name: SeatName,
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
        #[command(flatten)]
        name: SeatName,
    },
    /// Release your claims of these files, of all of them when none is
    /// named; from a folder of repositories (`--repo`, or the current
    /// directory), in every repository under it.
    Release {
        files: Vec<String>,
        #[command(flatten)]
        name: SeatName,
    },
    /// When codeglance seems not to work: which repository it would serve
    /// here, its cache, the semantic search model, the server and hooks
    /// registered in Claude Code, Codex and Antigravity, and this version.
    /// Read only, no network; exits 1 when a check fails.
    Doctor {
        /// Test server search availability and run one local model query.
        #[arg(long)]
        probe_search: bool,
        /// The report as one JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Print as one JSON array the permission rules, `mcp(<server>/<tool>)`,
    /// for every tool of the server that only reads, for an agent's
    /// launcher to allow. Needs no repository.
    AgyAllow {
        /// The name the server is registered under in the agent.
        #[arg(long, value_name = "NAME", default_value = crate::server::SERVER_NAME)]
        server: String,
        /// Also the board's tools (board, claim, note, release): they write
        /// to the board only. An agent nobody watches stops at its first
        /// board call without them.
        #[arg(long)]
        board: bool,
    },
    /// Print the skill that tells an agent the uses the tools' descriptions
    /// leave out (another repository, a review, the board, a refused read),
    /// for an agent's skills folder: `codeglance skill > ~/.claude/skills/codeglance/SKILL.md`.
    /// Needs no repository.
    Skill,
    /// Download the semantic search model once (macOS, 252 MB): checked
    /// against its pinned checksum, unpacked into ~/.cache/codeglance/coreml.
    Model,
    /// The grammars of languages not compiled in (C#): list, add or remove
    /// one, a shared library checked against its pinned SHA-256.
    Grammar {
        #[command(subcommand)]
        action: grammar::Action,
    },
    /// Claude Code and Codex hooks (the event on stdin): PreToolUse refuses
    /// reading a long source file whole, pointing to its outline; the board
    /// comes to the session, with word of others' claims on a file it
    /// changed. With a subcommand, git's own hooks.
    Hook {
        #[command(subcommand)]
        git: Option<GitHook>,
    },
    /// For whoever works on search: the evaluation set (eval/ of
    /// codeglance's repository) asked of its corpora, cloned by hand at
    /// their pinned commits; first place, in the ten and MRR per corpus,
    /// language and split, for the whole formula and the cosine alone.
    #[command(hide = true)]
    Eval {
        /// The folder the corpora are cloned in, one folder each by name.
        #[arg(long, value_name = "DIR")]
        corpora: PathBuf,
        /// The folder of corpora.toml and questions.jsonl.
        #[arg(long, value_name = "DIR", default_value = "eval")]
        set: PathBuf,
        /// The questions to ask, a file in the set's folder
        /// (identifier_questions.jsonl: queries that name the code).
        #[arg(long, value_name = "FILE", default_value = crate::eval::QUESTIONS_FILE)]
        questions: PathBuf,
        /// Which questions to ask.
        #[arg(long, value_enum, default_value_t = Splits::All)]
        split: Splits,
        /// Where the corpora's outlines and vectors are kept: a folder of
        /// their own, so an evaluation never fills the user's cache.
        #[arg(long, value_name = "DIR")]
        cache: PathBuf,
        /// Audit the first 20 hits and rerank K by comments and signatures (JSON).
        #[arg(long, value_parser = clap::value_parser!(u8).range(10..=20))]
        audit: Option<u8>,
        /// Compare query and header embeddings instead of BM25 in the audit.
        #[arg(long, requires = "audit")]
        semantic: bool,
        /// The rows and every question's places as one JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Moved to envai: forwards to `envai recall`, for the habits and
    /// instructions of the 0.3 releases that had it.
    #[command(hide = true, disable_help_flag = true)]
    Recall {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
}

/// Git's own hooks, for every commit whoever makes it.
#[derive(Subcommand)]
pub enum GitHook {
    /// Run as git's pre-commit hook: refuses a commit that stages changes
    /// in what another agent claimed on the board of this repository or of
    /// any worktree of it, naming who, why and until when. The committer's
    /// own claims (its server above it, or the name in CODEGLANCE_AS) and
    /// ended ones never stop it; a board that cannot be read lets it go
    /// with a warning.
    PreCommit,
    /// Install the pre-commit hook in this repository's hooks folder
    /// (core.hooksPath, or the one its worktrees share).
    InstallGit {
        /// Replace a pre-commit hook that is not codeglance's, keeping it
        /// as pre-commit.before-codeglance.
        #[arg(long)]
        force: bool,
    },
}

/// How many latest days `stats --config-dir` counts when not told.
const STATS_DAYS: u64 = 7;

/// The name the command line writes on the board under when neither
/// `--as` nor `CODEGLANCE_AS` (which git's pre-commit hook reads too, so
/// one agent is one name for both) gives one.
const CLI_SEAT: &str = "cli";

/// The name `board`, `note`, `claim` and `release` write under.
#[derive(Args)]
pub struct SeatName {
    /// Your name on the board, for agents without the MCP server
    /// (default: CODEGLANCE_AS, then `cli`).
    #[arg(long = "as", value_name = "NAME")]
    given: Option<String>,
}

impl SeatName {
    /// `--as` as given, an empty one refused later like any bad name;
    /// without it `CODEGLANCE_AS`, unless it is empty, which is no name.
    pub fn resolve(self) -> String {
        self.given
            .or_else(|| {
                std::env::var(AS_ENV)
                    .ok()
                    .filter(|name| !name.trim().is_empty())
            })
            .unwrap_or_else(|| CLI_SEAT.to_owned())
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Agent {
    Claude,
    Codex,
    #[value(alias = "antigravity")]
    Agy,
}

impl Agent {
    pub fn guide(self) -> &'static str {
        match self {
            Self::Claude => {
                "For implementations use read_symbol with names batched together. For search_code, describe the behavior in English. Set context=true for implementation work. Use find_uses with impact=true before editing. To skip repeated code, pass previous Implementation IDs in seen. Keep identifiers, paths and literals exact. Reply in the user's language. Use grep for literal text and exhaustive matches."
            }
            Self::Codex | Self::Agy => {
                "For definitions use `codeglance find NAME`, for source `codeglance read A B`, before edits `codeglance uses NAME --impact`. Reuse Implementation IDs with --seen ID. Outline with `codeglance file PATH` or `codeglance map DIR --budget 800`. For `codeglance search QUERY`, describe the behavior in English. Keep identifiers, paths and literals exact. Reply in the user's language. Add --context for implementation work. Use rg for literal text, logs and exhaustive matches."
            }
        }
    }
}

#[test]
fn guidance_matches_the_envai_contract() {
    for name in ["claude", "codex", "agy", "antigravity"] {
        let cli = Cli::try_parse_from(["codeglance", "instructions", "--agent", name]).unwrap();
        let Command::Instructions { agent } = cli.command else {
            panic!()
        };
        let text = agent.guide();
        assert!(
            text.contains("in English") && text.contains("identifiers, paths and literals exact")
        );
        assert!(text.contains("user's language"));
        assert!(
            text.starts_with("For ")
                && text.len() < 500
                && text.is_ascii()
                && !text.contains(['<', '>', '\n'])
        );
    }
}
