//! `codeglance stats`: what the sessions spent, of the project or of every
//! project in a configuration folder.

use super::args::Cli;
use anyhow::{Context, Result};
use codeglance::sessions;
use codeglance::stats::Window;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const SECONDS_A_DAY: u64 = 24 * 60 * 60;

/// The latest `sessions` of the project, whole, or with `config_dir` what
/// every session there wrote in the latest `days`; as text, or as JSON.
pub fn print(
    cli: &Cli,
    sessions: usize,
    config_dir: Option<&Path>,
    days: u64,
    json: bool,
) -> Result<()> {
    let (paths, window) = match config_dir {
        Some(config) => {
            let since = window_start(days);
            (
                sessions::project::transcripts_since(config, since)?,
                Window::Since(epoch_seconds(since)),
            )
        }
        None => (latest_sessions(cli, sessions)?, Window::Whole),
    };
    let report = match json {
        true => codeglance::stats::report_json(&paths, window),
        false => codeglance::stats::report(&paths, window),
    };
    println!("{report}");
    Ok(())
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

/// The latest transcripts of the project `--repo` names, or the current
/// directory is in.
fn latest_sessions(cli: &Cli, sessions: usize) -> Result<Vec<PathBuf>> {
    let config = sessions::project::config_dir().context(NO_CONFIG)?;
    let dir = match &cli.repo {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()?,
    };
    sessions::project::latest_transcripts(&config, &dir, sessions)
}

/// Neither `$CLAUDE_CONFIG_DIR` nor `$HOME` is set.
const NO_CONFIG: &str = "no Claude Code configuration: set CLAUDE_CONFIG_DIR or an absolute HOME, or pass --config-dir <dir>";
