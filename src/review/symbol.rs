//! Who uses a definition, asked of any name rather than of a change:
//! `codeglance uses` and the find_uses tool. The same pass a review makes
//! of each definition it lists (`rows_of`, then `chain::reach`), over the
//! definitions named exactly as asked, so an agent about to change one sees
//! what it would break without grepping for the name.

use super::{CHAIN_DEPTH_MAX, Review, chain, render, rows_of};
use crate::find::Definition;
use crate::lookup::{self, Exact};
use crate::repo::Repo;
use crate::several::{self, Answer, Answered, Names};
use crate::shown::echoed;
use anyhow::Result;

/// How many levels of callers `uses` follows when not told: the direct
/// uses only.
pub const USES_DEPTH: usize = 1;
/// Of the definitions of one name, at most this many are followed; the
/// rest are listed, not looked up.
pub const DEFINITIONS_MAX: usize = 5;
/// Said once under every answer: uses are found by name.
const NOTE: &str = "Uses are names in code, found by name and not by type: a common name \
(`new`, `run`) gathers other types' calls too. \"used\" is in its own file or one importing it, \
\"by name\" with no import of it";

impl Review {
    /// For each name in `asked` (a string split as `several::Names` does, a list's
    /// elements each whole, `Class.method`
    /// to take one of many), the definitions named exactly so, where each is
    /// used, the tests that name it and its callers `depth` levels up (at
    /// most `CHAIN_DEPTH_MAX`). One pass over the code, and one more for each
    /// level past the first.
    pub fn uses_of(&self, asked: impl Into<Names>, depth: usize) -> Result<Answered> {
        let repo = self.source.scan()?;
        let code = lookup::code_files(&self.outlines, &repo, None)?;
        several::answer(&asked.into(), |name| {
            self.uses_one(&repo, name, &code, depth)
        })
    }

    fn uses_one(&self, repo: &Repo, asked: &str, code: &[String], depth: usize) -> Result<Answer> {
        let exact = lookup::exact(&self.outlines, repo, asked, code)?;
        let status = exact.status();
        let (kept, total, unsearched) = match exact {
            Exact::None(answer) => return Ok(answer),
            Exact::Some {
                kept,
                total,
                unsearched,
            } => (kept, total, unsearched),
        };
        let (shown, hidden) = kept.split_at(kept.len().min(DEFINITIONS_MAX));
        let (rows, _) = rows_of(repo, &self.outlines, &self.regions, shown, Vec::new())?;
        let reaches = chain::reach(repo, &self.outlines, &self.regions, &rows, depth)?;
        let text = answer(asked, total, (&rows, &reaches), hidden, depth);
        Ok(Answer::with(unsearched.after(text), status))
    }
}

/// The answer for `asked`: its definitions with their uses, what was left
/// out, and the notes that say how far to trust it.
fn answer(
    asked: &str,
    total: usize,
    (rows, reaches): (&[super::Row], &[super::Reach]),
    hidden: &[Definition],
    depth: usize,
) -> String {
    let mut lines = Vec::new();
    if total > 1 {
        lines.push(format!(
            "{total} definitions named `{}`, each with its own uses; `Class.method` takes one",
            echoed(asked)
        ));
    }
    let (body, chained) = render::definitions(rows, reaches);
    lines.extend(body);
    if !hidden.is_empty() {
        lines.push(format!(
            "… {} more of that name, not followed:\n{}",
            hidden.len(),
            crate::render::definitions(&hidden[0].name, hidden, hidden.len())
        ));
    }
    if depth > CHAIN_DEPTH_MAX {
        lines.push(format!(
            "callers followed {CHAIN_DEPTH_MAX} levels, the most"
        ));
    }
    if chained {
        lines.push(format!("{}.", render::CHAIN_NOTE));
    }
    lines.push(format!("{NOTE}."));
    lines.join("\n")
}
