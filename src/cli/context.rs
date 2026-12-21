//! The bounded hook worker can also be run directly for offline evaluation.
use super::{args::Cli, model};
use anyhow::Result;
use codeglance::hook::prompt_context::{MAX_INPUT, candidate, linked_locations, locations};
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
    let output = if std::env::var("CODEGLANCE_LINKED_CONTEXT").as_deref() == Ok("1") {
        linked_locations(&ranked.hits, |path| {
            root.source().scan().ok()?.read(path).ok()
        })
    } else {
        locations(&ranked.hits)
    };
    if let Some(text) = output {
        println!("{text}");
    }
    Ok(())
}
