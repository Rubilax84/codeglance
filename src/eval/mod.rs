//! `codeglance eval`: how well search finds code, measured the same way
//! every time. A set (`eval/` of this repository) is plain-language
//! questions about public repositories pinned to a commit; each question
//! is put to the very search `search_code` runs, under the whole formula
//! and under the cosine alone, and scored by where its answer came. The
//! question text is only embedded and split into words, never run.

pub mod audit;
pub mod corpora;
pub mod question;
pub mod report;
pub mod score;

use crate::repo::Root;
use crate::search::progress::index_on_stderr;
use crate::search::{COSINE_ALONE, Search, WEIGHTS, Weights};
use anyhow::{Context, Result, ensure};
use corpora::Corpus;
use question::{Question, Splits};
use report::Outcome;
use std::path::Path;

/// The files of a set, in its folder.
pub const CORPORA_FILE: &str = "corpora.toml";
pub const QUESTIONS_FILE: &str = "questions.jsonl";
/// Questions that name the code they ask for, which `QUESTIONS_FILE`
/// avoids by design: where the words of the files count most.
pub const IDENTIFIER_QUESTIONS_FILE: &str = "identifier_questions.jsonl";

/// The corpora and the questions about them.
#[derive(Debug, Clone)]
pub struct Set {
    pub corpora: Vec<Corpus>,
    pub questions: Vec<Question>,
}

impl Set {
    /// The set in `dir`: its `corpora.toml` and the questions of
    /// `questions` (`QUESTIONS_FILE`, or another file of the folder).
    pub fn load(dir: &Path, questions: &Path) -> Result<Set> {
        let read = |name: &Path| {
            let path = dir.join(name);
            std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
        };
        Set::new(
            corpora::parse(&read(Path::new(CORPORA_FILE))?)?,
            question::parse(&read(questions)?)?,
        )
    }

    /// Refused when a question names a corpus the set does not have, or
    /// gives it another language than the corpus has.
    pub fn new(corpora: Vec<Corpus>, questions: Vec<Question>) -> Result<Set> {
        for question in &questions {
            let corpus = corpora.iter().find(|c| c.name == question.corpus);
            let corpus = corpus
                .with_context(|| format!("no corpus {:?} for {:?}", question.corpus, question.q))?;
            ensure!(
                corpus.lang == question.lang,
                "{:?} is about {} ({}), not {}",
                question.q,
                corpus.name,
                corpus.lang,
                question.lang
            );
        }
        Ok(Set { corpora, questions })
    }

    /// Only the questions of `splits`.
    pub fn only(mut self, splits: Splits) -> Set {
        self.questions
            .retain(|question| splits.takes(question.split));
        self
    }

    /// The corpora some question asks about, in the set's order.
    fn asked(&self) -> impl Iterator<Item = &Corpus> {
        self.corpora
            .iter()
            .filter(|corpus| self.questions.iter().any(|q| q.corpus == corpus.name))
    }
}

/// The two arms every question is put to.
const ARMS: [Weights; 2] = [WEIGHTS, COSINE_ALONE];

/// Every question of `set` asked of its corpus in `corpora`, each corpus
/// indexed first (progress on stderr, then `said` its totals and time).
/// Every corpus is checked to be at its commit before anything is indexed;
/// `open` gives the search of a corpus, its model and caches.
pub fn run(
    set: &Set,
    corpora: &Path,
    open: &dyn Fn(&Root) -> Result<Search>,
    said: &mut dyn FnMut(String),
) -> Result<Vec<Outcome>> {
    let mut outcomes = Vec::new();
    visit(set, corpora, open, said, |_, search, questions| {
        for question in questions {
            let [whole, cosine] = ARMS.map(|weights| place(search, question, weights));
            outcomes.push(Outcome::of(question, whole?, cosine?));
        }
        Ok(())
    })?;
    Ok(outcomes)
}

fn visit(
    set: &Set,
    corpora: &Path,
    open: &dyn Fn(&Root) -> Result<Search>,
    said: &mut dyn FnMut(String),
    mut evaluate: impl FnMut(&Root, &Search, Vec<&Question>) -> Result<()>,
) -> Result<()> {
    let checkouts = set
        .asked()
        .map(|corpus| Ok((corpus, corpora::checkout(corpora, corpus)?)))
        .collect::<Result<Vec<_>>>()?;
    for (corpus, dir) in checkouts {
        let root = Root::find(&dir)?;
        let search = open(&root)?;
        said(format!(
            "{}: {}",
            corpus.name,
            index_on_stderr(&search, None)?
        ));
        let questions = set
            .questions
            .iter()
            .filter(|q| q.corpus == corpus.name)
            .collect();
        evaluate(&root, &search, questions)?;
    }
    Ok(())
}

/// Where the answer of `question` came under `weights`. The corpus was
/// indexed whole first, so no file is left out of the ranking.
fn place(search: &Search, question: &Question, weights: Weights) -> Result<Option<usize>> {
    let ranked = search.ranked(&question.q, None, weights)?;
    Ok(score::rank(&ranked.hits, question))
}
