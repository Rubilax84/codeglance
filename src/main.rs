use anyhow::Result;
use clap::{Parser, Subcommand};
use codeglance::cache::{FileCache, PRUNE_AGE};
use codeglance::repo::Repo;
use codeglance::{server, tools::Tools};
use std::path::PathBuf;

/// The shape of a repository for an AI coding agent: projects, file maps,
/// outlines and definitions, read through git.
#[derive(Parser)]
#[command(name = "codeglance", version, about)]
struct Cli {
    /// The repository to look at (default: the one holding the current directory).
    #[arg(long, global = true, value_name = "DIR")]
    repo: Option<PathBuf>,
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
}

fn main() {
    if let Err(error) = run(Cli::parse()) {
        eprintln!("codeglance: {error:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let start = match cli.repo {
        Some(dir) => dir,
        None => std::env::current_dir()?,
    };
    let root = Repo::toplevel(&start)?;
    let answer = match cli.command {
        Command::Serve => {
            FileCache::new(&root).prune(PRUNE_AGE);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            return runtime.block_on(server::serve(Tools::standard(root)));
        }
        Command::Projects => Tools::standard(root).list_projects()?,
        Command::Map { target } => Tools::standard(root).map_project(&target)?,
        Command::File { path } => Tools::standard(root).map_file(&path)?,
        Command::Find { name, target } => {
            Tools::standard(root).find_symbol(&name, target.as_deref())?
        }
    };
    println!("{answer}");
    Ok(())
}
