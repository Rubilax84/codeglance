//! The questions of an evaluation set: one JSON object a line, a phrase in
//! plain words and where the code that answers it is.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Where an answer is: its file, its symbol (`Type.method` for a method)
/// and a line inside its definition, the line a hit has to cover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub file: String,
    pub symbol: String,
    pub line: usize,
}

/// Half of a set is tuned on, the other half never looked at while tuning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Split {
    Tune,
    Held,
}

/// Which questions a run asks, and which a row of its report counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Splits {
    Tune,
    Held,
    All,
}

impl Splits {
    pub fn of(split: Split) -> Splits {
        match split {
            Split::Tune => Splits::Tune,
            Split::Held => Splits::Held,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Splits::Tune => "tune",
            Splits::Held => "held",
            Splits::All => "all",
        }
    }

    pub fn takes(self, split: Split) -> bool {
        match self {
            Splits::Tune => split == Split::Tune,
            Splits::Held => split == Split::Held,
            Splits::All => true,
        }
    }
}

/// One question. Fields the scoring does not read (`kind`, `difficulty`)
/// stay in the file for whoever reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Question {
    pub corpus: String,
    pub lang: String,
    pub q: String,
    #[serde(flatten)]
    pub answer: Answer,
    /// Other definitions that answer it as well.
    #[serde(default)]
    pub also: Vec<Answer>,
    pub split: Split,
}

impl Question {
    /// Every definition that answers it, the main one first.
    pub fn answers(&self) -> impl Iterator<Item = &Answer> {
        std::iter::once(&self.answer).chain(&self.also)
    }
}

/// The questions of a JSON Lines text, blank lines skipped; an error names
/// the line.
pub fn parse(text: &str) -> Result<Vec<Question>> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            serde_json::from_str(line).with_context(|| format!("question on line {}", index + 1))
        })
        .collect()
}
