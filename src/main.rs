//! The `codeglance` command: reads the line and hands it to its job.

mod cli;

use clap::Parser;
use cli::args::{Cli, Command};
use codeglance::grammar;

fn main() {
    let cli = Cli::parse();
    let result = match &cli.command {
        Command::Hook { git: None } => {
            cli::hook::run();
            Ok(())
        }
        Command::Hook { git: Some(hook) } => cli::hook::git(hook),
        Command::Context => cli::context::preview(&cli),
        Command::Model => cli::model::install(),
        Command::Doctor { json, probe_search } => cli::doctor::run(&cli, *json, *probe_search),
        Command::Instructions { agent } => {
            println!("{}", agent.guide());
            Ok(())
        }
        Command::AgyAllow { server, board } => cli::agy_allow::print(server, *board),
        Command::Skill => cli::skill::print(),
        Command::Recall { args } => cli::recall::forward(args),
        Command::Grammar { action } => grammar::run(action),
        Command::Eval {
            corpora,
            set,
            questions,
            split,
            cache,
            json,
            audit,
            semantic,
        } => cli::eval::print(
            &cli,
            corpora,
            set,
            questions,
            *split,
            cache,
            cli::eval::Output::new(*json, *audit, *semantic),
        ),
        Command::Stats {
            adoption,
            sessions,
            config_dir,
            days,
            json,
            compact,
        } => cli::stats::print(
            &cli,
            *sessions,
            config_dir.as_deref(),
            *days,
            *json,
            *adoption,
            *compact,
        ),
        _ => cli::dispatch::run(cli),
    };
    if let Err(error) = result {
        eprintln!("codeglance: {error:#}");
        std::process::exit(1);
    }
}
