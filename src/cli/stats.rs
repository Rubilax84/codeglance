//! `codeglance stats`: what the sessions spent, of the project or of every
//! project in a configuration folder, read from the profile the agent in
//! the folder gets and from Codex's directory beside it.

use super::args::Cli;
use anyhow::{Context, Result, anyhow};
use codeglance::sessions::codex::{self, CodexDir};
use codeglance::sessions::profile::{self, Profile};
use codeglance::sessions::{self, envai, project};
use codeglance::shown_path::shown_path;
use codeglance::stats::{Session, Window, codex_sessions, newest_first};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const SECONDS_A_DAY: u64 = 24 * 60 * 60;

/// The latest `sessions` of the project, whole, or with `config_dir` alone
/// what every session there wrote in the latest `days`; as text, or as
/// JSON. A `config_dir` is Claude Code's or Codex's, told by its layout;
/// without one, both agents' sessions of the project are counted. Each
/// directory read is named first: on stdout before the text, on stderr
/// beside the JSON, which stays one object.
pub fn print(
    cli: &Cli,
    sessions: Option<usize>,
    config_dir: Option<&Path>,
    days: u64,
    json: bool,
    adoption: bool,
    compact: bool,
) -> Result<()> {
    let dir = match &cli.repo {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()?,
    };
    let home = codeglance::home::home();
    let say = |line: String| match json || adoption {
        true => eprintln!("{line}"),
        false => println!("{line}"),
    };
    let found = match config_dir.filter(|given| codex::is_codex_dir(given)) {
        Some(given) => {
            let given = CodexDir {
                dir: given.to_path_buf(),
                why: Some("from --config-dir"),
            };
            say(named_codex(&given, home.as_deref()));
            of_codex(&given.dir, &dir, sessions, days)
        }
        None => of_claude_and_codex(&dir, sessions, config_dir, days, home.as_deref(), say)?,
    };
    if adoption {
        let summary = codeglance::stats::adoption(&found);
        if json {
            let mut report: serde_json::Value =
                serde_json::from_str(&codeglance::stats::report_json_of(&found))?;
            report["adoption"] = summary;
            println!("{report}");
        } else {
            println!("{}", serde_json::to_string_pretty(&summary)?);
        }
        return Ok(());
    }
    let report = match (json, compact) {
        (true, _) => codeglance::stats::report_json_of(&found),
        (false, true) => codeglance::stats::report_compact_of(&found),
        (false, false) => codeglance::stats::report_of(&found),
    };
    println!("{report}");
    Ok(())
}

/// The sessions in Codex's directory `codex`: the latest `sessions` of the
/// project at `dir`, or with none asked every project's in the latest
/// `days`.
fn of_codex(codex: &Path, dir: &Path, sessions: Option<usize>, days: u64) -> Vec<Session> {
    match sessions {
        Some(count) => latest_codex(codex, dir, count),
        None => {
            let since = epoch_seconds(window_start(days));
            codex_sessions(&codex::rollouts(codex, Some(since)), Window::Since(since))
        }
    }
}

/// The latest `count` Codex sessions of the project at `dir`.
fn latest_codex(codex: &Path, dir: &Path, count: usize) -> Vec<Session> {
    let rollouts = codex::of_project(&codex::rollouts(codex, None), dir, count);
    codex_sessions(&rollouts, Window::Whole)
}

/// Claude Code's sessions from the profile picked, and without
/// `config_dir` the project's Codex sessions beside them, newest first.
/// The project having none of Claude Code's is an error only when Codex
/// has none either.
fn of_claude_and_codex(
    dir: &Path,
    sessions: Option<usize>,
    config_dir: Option<&Path>,
    days: u64,
    home: Option<&Path>,
    say: impl Fn(String),
) -> Result<Vec<Session>> {
    let profile = profile::pick(
        config_dir,
        std::env::var_os(project::CONFIG_ENV),
        || envai::profile(dir),
        home.map(Path::to_path_buf),
    )
    .context(NO_CONFIG)?;
    say(named(&profile, home));
    let kept = sessions::sessions_dir();
    let claude =
        |paths: &[PathBuf], window| codeglance::stats::sessions(paths, window, kept.as_deref());
    if let (Some(config), None) = (config_dir, sessions) {
        let since = window_start(days);
        let paths = project::transcripts_since(config, since)?;
        return Ok(claude(&paths, Window::Since(epoch_seconds(since))));
    }
    let count = sessions.unwrap_or(sessions::LATEST_SESSIONS);
    let codex = match config_dir {
        Some(_) => None,
        None => codex::pick(
            std::env::var_os(codex::CODEX_ENV),
            home.map(Path::to_path_buf),
        ),
    };
    let codex = match codex {
        Some(found) => {
            say(named_codex(&found, home));
            latest_codex(&found.dir, dir, count)
        }
        None => Vec::new(),
    };
    let claude = match latest_sessions(&profile.dir, dir, count, home) {
        Ok(paths) => claude(&paths, Window::Whole),
        Err(_) if !codex.is_empty() => Vec::new(),
        Err(error) => return Err(error),
    };
    Ok(newest_first(claude, codex))
}

/// `codex: ~/.codex (from CODEX_HOME)`; the default says no why.
fn named_codex(codex: &CodexDir, home: Option<&Path>) -> String {
    let dir = shown_path(&codex.dir, home);
    match codex.why {
        Some(why) => format!("codex: {dir} ({why})"),
        None => format!("codex: {dir}"),
    }
}

/// `profile: ~/.claude-work (from envai)`; the default says no why.
fn named(profile: &Profile, home: Option<&Path>) -> String {
    let dir = shown_path(&profile.dir, home);
    match profile.source.why() {
        Some(why) => format!("profile: {dir} ({why})"),
        None => format!("profile: {dir}"),
    }
}

/// `days` before now, or 1970 for a window past it.
fn window_start(days: u64) -> SystemTime {
    let window = Duration::from_secs(days.saturating_mul(SECONDS_A_DAY));
    SystemTime::now()
        .checked_sub(window)
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn epoch_seconds(at: SystemTime) -> i64 {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(seconds.as_secs()).unwrap_or(i64::MAX)
}

/// The latest `count` transcripts of the project at `dir` in `config`.
/// With none there, the error names another profile of `home` that has
/// some, with the options that read it.
fn latest_sessions(
    config: &Path,
    dir: &Path,
    count: usize,
    home: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    project::latest_transcripts(config, dir, count).map_err(|error| {
        let Some((home, other)) =
            home.and_then(|home| Some((home, elsewhere(config, dir, home)?)))
        else {
            return error;
        };
        let other = shown_path(&other, Some(home));
        anyhow!(
            "{error}\n{other} has sessions of this folder: codeglance stats --config-dir {other} --sessions {count}"
        )
    })
}

/// The first other profile in `home` with a session of the project at `dir`.
fn elsewhere(config: &Path, dir: &Path, home: &Path) -> Option<PathBuf> {
    profile::others(home, config)
        .into_iter()
        .find(|other| project::latest_transcripts(other, dir, 1).is_ok())
}

/// Neither `$CLAUDE_CONFIG_DIR` nor `$HOME` is set.
const NO_CONFIG: &str = "no Claude Code configuration: set CLAUDE_CONFIG_DIR or an absolute HOME, or pass --config-dir <dir>";
