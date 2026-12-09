//! `codeglance stats`: what the sessions spent, of the project or of every
//! project in a configuration folder.

use super::args::Cli;
use anyhow::{Context, Result};
use codeglance::sessions;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const SECONDS_A_DAY: u64 = 24 * 60 * 60;

/// The latest `sessions` of the project, or with `config_dir` every
/// session written there in the latest `days`; as text, or as JSON.
pub fn print(
    cli: &Cli,
    sessions: usize,
    config_dir: Option<&Path>,
    days: u64,
    json: bool,
) -> Result<()> {
    let paths = match config_dir {
        Some(config) => {
            let window = Duration::from_secs(days.saturating_mul(SECONDS_A_DAY));
            let since = SystemTime::now()
                .checked_sub(window)
                .unwrap_or(SystemTime::UNIX_EPOCH);
            sessions::project::transcripts_since(config, since)?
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
    let config = sessions::project::config_dir().context(NO_CONFIG)?;
    let dir = match &cli.repo {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()?,
    };
    sessions::project::latest_transcripts(&config, &dir, sessions)
}

/// Neither `$CLAUDE_CONFIG_DIR` nor `$HOME` is set.
const NO_CONFIG: &str = "no Claude Code configuration: set CLAUDE_CONFIG_DIR or an absolute HOME, or pass --config-dir <dir>";
