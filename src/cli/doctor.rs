//! `codeglance doctor`: the environment read once, every check run, the
//! report printed, and the exit status 1 when one of them failed.

use super::args::Cli;
use anyhow::Result;
use codeglance::doctor::{self, Places, Started, render};
use codeglance::embed::MODEL_ENV;
use codeglance::sessions::project::CONFIG_ENV;
use std::io::Write;

const PATH_ENV: &str = "PATH";

pub fn run(cli: &Cli, json: bool) -> Result<()> {
    let start = match &cli.repo {
        Some(repo) => repo.clone(),
        None => std::env::current_dir()?,
    };
    let started = Started {
        places: Places {
            home: codeglance::home::home(),
            claude_config: std::env::var_os(CONFIG_ENV),
            codex_home: std::env::var_os(doctor::CODEX_HOME_ENV),
        },
        model: cli.model.clone(),
        tokenizer: cli.tokenizer.clone(),
        model_env: std::env::var_os(MODEL_ENV),
        path: std::env::var_os(PATH_ENV),
        this: std::env::current_exe().ok(),
    };
    let checks = doctor::checks(&doctor::probes(&started, &start));
    let report = match json {
        true => render::json(&checks),
        false => render::text(&checks),
    };
    print!("{}", report.trim_end());
    println!();
    if !doctor::healthy(&checks) {
        std::io::stdout().flush()?;
        std::process::exit(1);
    }
    Ok(())
}
