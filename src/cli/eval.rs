//! `codeglance eval`: the evaluation set asked of its corpora with the
//! model of the command line, the caches in a folder of their own.

use super::args::Cli;
use super::model::required;
use anyhow::{Context, Result, ensure};
use codeglance::cache_dir::CacheDir;
use codeglance::eval::question::Splits;
use codeglance::eval::{self, Set, report};
use codeglance::repo::Root;
use codeglance::search::Search;
use std::path::Path;

pub enum Output {
    Table,
    Json,
    Audit(u8, bool),
}

impl Output {
    pub fn new(json: bool, audit: Option<u8>, semantic: bool) -> Self {
        match audit {
            Some(k) => Self::Audit(k, semantic),
            None if json => Self::Json,
            None => Self::Table,
        }
    }
}

/// Where each place of the set came, as a table on stdout or one JSON
/// object; each corpus's indexing on stderr.
pub fn print(
    cli: &Cli,
    corpora: &Path,
    set: &Path,
    questions: &Path,
    splits: Splits,
    cache: &Path,
    output: Output,
) -> Result<()> {
    let set = Set::load(set, questions)?.only(splits);
    ensure!(!set.questions.is_empty(), "no questions in that split");
    let embedder = required(&cli.model, &cli.tokenizer)?;
    std::fs::create_dir_all(cache).with_context(|| format!("making {}", cache.display()))?;
    let cache = cache.canonicalize()?;
    let open = |root: &Root| {
        let kept = CacheDir::under(&cache, root.dir());
        Ok(Search::kept_in(root, embedder.clone(), &kept, &kept))
    };
    if let Output::Audit(k, semantic) = output {
        let rows = eval::audit::compare(
            &set,
            corpora,
            &open,
            &mut |line| eprintln!("{line}"),
            k,
            semantic.then_some(embedder.as_ref()),
        )?;
        println!("{}", serde_json::to_string(&rows)?);
        return Ok(());
    }
    let outcomes = eval::run(&set, corpora, &open, &mut |line| eprintln!("{line}"))?;
    let rows = report::rows(&outcomes);
    if matches!(output, Output::Json) {
        println!("{}", report::json(&rows, &outcomes));
    } else {
        println!("{}", report::table(&rows));
    }
    Ok(())
}
