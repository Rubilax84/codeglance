//! The repositories a set asks about, each pinned to a commit, and the
//! check that a checkout of one is at that commit, untouched. The
//! evaluation never downloads them: whoever runs it clones them (see
//! `eval/README.md`), so nothing reaches the network on its own.

use crate::repo::git;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// One repository of the set.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Corpus {
    /// Its folder in the corpora folder: a plain name, never a path.
    pub name: String,
    pub lang: String,
    /// Where it is cloned from; only `eval/README.md` and the reader use it.
    pub url: String,
    /// The full commit id the questions were written against.
    pub commit: String,
}

#[derive(Deserialize)]
struct Manifest {
    corpus: Vec<Corpus>,
}

const COMMIT_HEX_DIGITS: usize = 40;

/// The corpora of a `corpora.toml`: `[[corpus]]` tables. A name that is
/// not one plain folder name, or a commit that is not a full id, is refused.
pub fn parse(text: &str) -> Result<Vec<Corpus>> {
    let manifest: Manifest = toml::from_str(text).context("reading the corpora")?;
    for corpus in &manifest.corpus {
        let name = corpus.name.as_str();
        ensure!(
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "corpus name {name:?}: letters, digits, - and _ only"
        );
        ensure!(
            corpus.commit.len() == COMMIT_HEX_DIGITS
                && corpus.commit.chars().all(|c| c.is_ascii_hexdigit()),
            "corpus {name}: the commit is a full 40-digit id, not {:?}",
            corpus.commit
        );
    }
    Ok(manifest.corpus)
}

/// The checkout of `corpus` in `corpora`, once it is its own repository,
/// at the pinned commit and without a change: a moved or edited corpus
/// would measure other code than the questions were written about.
pub fn checkout(corpora: &Path, corpus: &Corpus) -> Result<PathBuf> {
    let dir = corpora.join(&corpus.name);
    let clone = format!(
        "git clone {} {name} && git -C {name} checkout {}",
        corpus.url,
        corpus.commit,
        name = corpus.name
    );
    ensure!(
        dir.is_dir(),
        "no {} in the corpora folder: {clone}",
        corpus.name
    );
    let top = git::run(&dir, &["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(String::from_utf8_lossy(&top).trim_end());
    ensure!(
        top.canonicalize()? == dir.canonicalize()?,
        "{} is not a repository of its own: {clone}",
        corpus.name
    );
    let head = git::run(&dir, &["rev-parse", "HEAD"])?;
    let head = String::from_utf8_lossy(&head);
    let head = head.trim_end();
    if !head.eq_ignore_ascii_case(&corpus.commit) {
        bail!(
            "{} is at {head}, the questions are pinned to {}: git -C {} checkout {}",
            corpus.name,
            corpus.commit,
            dir.display(),
            corpus.commit
        );
    }
    let changes = git::worktree_changes(&dir, git::CALL_LIMIT)?;
    ensure!(
        changes.is_empty(),
        "{} has {} changed or untracked files: the questions are about the commit alone \
         (git -C {} status)",
        corpus.name,
        changes.len(),
        dir.display()
    );
    Ok(dir)
}
