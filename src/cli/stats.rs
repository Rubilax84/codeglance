//! `codeglance stats`: what the sessions spent, of the project or of every
//! project in a configuration folder, read from the profile the agent in
//! the folder gets.

use super::args::Cli;
use anyhow::{Context, Result, anyhow};
use codeglance::sessions::profile::{self, Profile};
use codeglance::sessions::{self, envai, project};
use codeglance::shown_path::shown_path;
use codeglance::stats::Window;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const SECONDS_A_DAY: u64 = 24 * 60 * 60;

/// The latest `sessions` of the project, whole, or with `config_dir` alone
/// what every session there wrote in the latest `days`; as text, or as
/// JSON. The profile read is named first: on stdout before the text, on
/// stderr beside the JSON, which stays one object.
pub fn print(
    cli: &Cli,
    sessions: Option<usize>,
    config_dir: Option<&Path>,
    days: u64,
    json: bool,
) -> Result<()> {
    let dir = match &cli.repo {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()?,
    };
    let home = codeglance::home::home();
    let profile = profile::pick(
        config_dir,
        std::env::var_os(project::CONFIG_ENV),
        || envai::profile(&dir),
        home.clone(),
    )
    .context(NO_CONFIG)?;
    let named = named(&profile, home.as_deref());
    match json {
        true => eprintln!("{named}"),
        false => println!("{named}"),
    }
    let (paths, window) = match (config_dir, sessions) {
        (Some(config), None) => {
            let since = window_start(days);
            (
                project::transcripts_since(config, since)?,
                Window::Since(epoch_seconds(since)),
            )
        }
        _ => {
            let count = sessions.unwrap_or(sessions::LATEST_SESSIONS);
            let found = latest_sessions(&profile.dir, &dir, count, home.as_deref())?;
            (found, Window::Whole)
        }
    };
    let kept = sessions::sessions_dir();
    let report = match json {
        true => codeglance::stats::report_json(&paths, window, kept.as_deref()),
        false => codeglance::stats::report(&paths, window, kept.as_deref()),
    };
    println!("{report}");
    Ok(())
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
