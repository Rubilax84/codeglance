//! `codeglance eval`: the evaluation set asked of its corpora with the
//! model of the command line, the caches in a folder of their own.

use super::args::Cli;
use super::model::embedder;
use anyhow::{Context, Result, ensure};
use codeglance::cache_dir::CacheDir;
use codeglance::embed::SETUP;
use codeglance::eval::question::Splits;
use codeglance::eval::{self, Set, report};
use codeglance::repo::Root;
use codeglance::search::Search;
use std::path::Path;

/// Where each place of the set came, as a table on stdout or one JSON
/// object; each corpus's indexing on stderr.
pub fn print(
    cli: &Cli,
    corpora: &Path,
    set: &Path,
    questions: &Path,
    splits: Splits,
    cache: &Path,
    json: bool,
) -> Result<()> {
    let set = Set::load(set, questions)?.only(splits);
    ensure!(!set.questions.is_empty(), "no questions in that split");
    let embedder = embedder(&cli.model, &cli.tokenizer).context(SETUP)?;
    std::fs::create_dir_all(cache).with_context(|| format!("making {}", cache.display()))?;
    let cache = cache.canonicalize()?;
    let open = |root: &Root| {
        let kept = CacheDir::under(&cache, root.dir());
        Ok(Search::kept_in(root, embedder.clone(), &kept, &kept))
    };
    let outcomes = eval::run(&set, corpora, &open, &mut |line| eprintln!("{line}"))?;
    let rows = report::rows(&outcomes);
    match json {
        true => println!("{}", report::json(&rows, &outcomes)),
        false => println!("{}", report::table(&rows)),
    }
    Ok(())
}
