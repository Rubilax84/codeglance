//! `codeglance doctor`: the environment read once, every check run, the
//! report printed, and the exit status 1 when one of them failed.

use super::args::Cli;
use anyhow::Result;
use codeglance::doctor::{self, Places, Started, render};
use codeglance::embed::MODEL_ENV;
use codeglance::sessions::project::CONFIG_ENV;
use std::io::Write;

const PATH_ENV: &str = "PATH";

pub fn run(cli: &Cli, json: bool, probe_search: bool) -> Result<()> {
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
    let mut checks = doctor::checks(&doctor::probes(&started, &start));
    if probe_search {
        use doctor::Check;
        let root = codeglance::repo::Root::find(&start);
        let model = super::model::required(&cli.model, &cli.tokenizer);
        checks.push(
            if root.as_ref().is_ok_and(|root| {
                super::model::server_search(root, model.as_ref().ok().cloned()).is_some()
            }) {
                Check::ok(
                    "search_code",
                    "offered by serve at this root (check client visibility separately)",
                )
            } else {
                Check::warn(
                    "search_code",
                    "not offered by serve at this root",
                    "start in a repository with a configured model",
                )
            },
        );
        checks.push(
            match model.and_then(|m| m.embed_query("find a definition")) {
                Ok(v) if !v.is_empty() => Check::ok("query embedding", "local query succeeded"),
                Ok(_) => Check::warn("query embedding", "empty embedding", "check the model"),
                Err(e) => Check::warn(
                    "query embedding",
                    format!("{e:#}"),
                    "check model and runtime",
                ),
            },
        );
    }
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
