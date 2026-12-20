//! The bounded hook worker can also be run directly for offline evaluation.
use super::{args::Cli, model};
use anyhow::Result;
use codeglance::hook::prompt_context::{MAX_INPUT, candidate, locations};
use codeglance::repo::{Repo, Root};
use codeglance::search::Search;
use std::io::Read;

pub fn preview(cli: &Cli) -> Result<()> {
    let mut task = String::new();
    std::io::stdin()
        .take((MAX_INPUT + 1) as u64)
        .read_to_string(&mut task)?;
    if !candidate(&task) {
        return Ok(());
    }
    let dir = cli.repo.clone().unwrap_or(std::env::current_dir()?);
    let root = Root::Repository(Repo::toplevel(&dir)?);
    let model = model::required(&cli.model, &cli.tokenizer)?;
    let ranked = Search::standard(&root, model).ranked_existing(&task)?;
    if let Some(text) = locations(&ranked.hits) {
        println!("{text}");
    }
    Ok(())
}
