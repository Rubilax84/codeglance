//! What an evaluation found, grouped: by corpus, by language and in all,
//! each split apart and both together; as a table or as one JSON object.

use super::question::{Question, Split, Splits};
use super::score::{Metrics, Tally};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Where one question's answer came, under the whole formula and under
/// the cosine alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub corpus: String,
    pub lang: String,
    pub split: Split,
    pub q: String,
    pub whole: Option<usize>,
    pub cosine: Option<usize>,
}

impl Outcome {
    pub fn of(question: &Question, whole: Option<usize>, cosine: Option<usize>) -> Outcome {
        Outcome {
            corpus: question.corpus.clone(),
            lang: question.lang.clone(),
            split: question.split,
            q: question.q.clone(),
            whole,
            cosine,
        }
    }
}

/// How a group of questions is named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Corpus,
    Language,
    All,
}

/// One line of the table.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub scope: Scope,
    pub name: String,
    /// `tune`, `held`, or `all` for both.
    pub split: Splits,
    pub questions: usize,
    pub whole: Metrics,
    pub cosine: Metrics,
}

/// The name of the row of every question.
const EVERY: &str = "all";

/// The rows: every corpus, every language and all questions, each for every
/// split asked and, when both were, for the two together.
pub fn rows(outcomes: &[Outcome]) -> Vec<Row> {
    type Key = (Scope, String, Splits);
    let mut groups: BTreeMap<Key, (Tally, Tally)> = BTreeMap::new();
    let both = outcomes.iter().any(|o| o.split == Split::Tune)
        && outcomes.iter().any(|o| o.split == Split::Held);
    for outcome in outcomes {
        let mut splits = vec![Splits::of(outcome.split)];
        if both {
            splits.push(Splits::All);
        }
        let names = [
            (Scope::Corpus, outcome.corpus.clone()),
            (Scope::Language, outcome.lang.clone()),
            (Scope::All, EVERY.to_owned()),
        ];
        for (scope, name) in names {
            for &split in &splits {
                let (whole, cosine) = groups.entry((scope, name.clone(), split)).or_default();
                whole.add(outcome.whole);
                cosine.add(outcome.cosine);
            }
        }
    }
    groups
        .into_iter()
        .map(|((scope, name, split), (whole, cosine))| Row {
            scope,
            name,
            split,
            questions: whole.questions(),
            whole: whole.metrics(),
            cosine: cosine.metrics(),
        })
        .collect()
}

/// A Markdown table, as `eval/README.md` keeps it.
pub fn table(rows: &[Row]) -> String {
    let mut lines = vec![
        "| group | split | n | first | in ten | MRR | cosine first | cosine in ten | cosine MRR |"
            .to_owned(),
        "|---|---|--:|--:|--:|--:|--:|--:|--:|".to_owned(),
    ];
    for row in rows {
        let group = match row.scope {
            Scope::Corpus => row.name.clone(),
            Scope::Language => format!("**{}**", row.name),
            Scope::All => "**all**".to_owned(),
        };
        let (w, c) = (&row.whole, &row.cosine);
        lines.push(format!(
            "| {group} | {} | {} | {} | {} | {:.2} | {} | {} | {:.2} |",
            row.split.label(),
            row.questions,
            percent(w.first),
            percent(w.in_ten),
            w.mrr,
            percent(c.first),
            percent(c.in_ten),
            c.mrr
        ));
    }
    lines.join("\n")
}

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

/// The rows and every question's places, as one object.
pub fn json(rows: &[Row], outcomes: &[Outcome]) -> Value {
    json!({ "rows": rows, "questions": outcomes })
}
