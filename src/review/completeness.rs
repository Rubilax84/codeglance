//! Advisory checks on current definitions. An unchanged caller may already
//! satisfy the contract, and a test reference does not prove coverage.
use super::{ROWS_MAX, Review, Verdict, heritage::Heritage, impact, limits};
use crate::shown::echoed;
use anyhow::Result;

// A change inside an interface may only appear as a changed member.
// Include the enclosing contract to see explicit implementations too.
pub(super) fn include_contracts(
    repo: &crate::repo::Repo,
    outlines: &crate::outlines::Outlines,
    changed: &mut Vec<crate::find::Definition>,
) -> Result<()> {
    let mut owners = std::collections::BTreeSet::new();
    for i in 0..changed.len() {
        let member = &changed[i];
        let Some(parent) = &member.parent else {
            continue;
        };
        if !owners.insert((member.path.clone(), parent.clone())) {
            continue;
        }
        let outline = outlines.of(repo, &member.path)?;
        if let Some(d) = crate::find::matches(parent, &member.path, &outline.symbols)
            .into_iter()
            .find(|d| {
                matches!(d.kind.label(), "interface" | "trait")
                    && (d.line..=d.end_line).contains(&member.line)
            })
            && !changed.contains(&d)
        {
            changed.push(d);
        }
    }
    Ok(())
}

impl Review {
    pub fn completeness(&self, reference: &str, depth: usize, compact: bool) -> Result<Verdict> {
        let measured = self.measure_contracts(reference, true, impact::demote_ambiguous)?;
        let reaches = self.chain(&measured, depth)?;
        let mut heritage = Heritage::default();
        let mut lines = vec![format!(
            "Change checklist against {} (advisory, current definitions only)",
            echoed(reference)
        )];
        let mut omitted = 0;
        let cap = if compact { 2 } else { 5 };
        for (row, reach) in measured.rows.iter().zip(reaches) {
            let d = &row.definition;
            lines.push(format!(
                "{}:{} {}",
                echoed(&d.path),
                d.line,
                echoed(&d.name)
            ));
            let mut shown = 0;
            for p in &row.used.confirmed {
                if measured
                    .hunks
                    .get(&p.path)
                    .is_some_and(|ranges| ranges.iter().any(|l| l.overlaps(p.line, p.line)))
                {
                    continue;
                }
                if shown >= cap {
                    omitted += 1;
                    continue;
                }
                let label = heritage.relation(&measured.repo, d, p).unwrap_or("Used by");
                lines.push(format!(
                    "  Check unchanged site  {label}  {}:{}",
                    echoed(&p.path),
                    p.line
                ));
                shown += 1;
            }
            let mut tests = std::collections::BTreeSet::new();
            for test in &reach.tests {
                if test.level > 1 || row.tests.confirmed.contains(&test.place) {
                    tests.insert(test.place.path.as_str());
                }
            }
            if tests.is_empty() {
                lines.push("  Check coverage  No linked test found".into());
            }
            for path in tests.iter().take(cap) {
                let state = if measured.hunks.contains_key(*path) {
                    "modified"
                } else {
                    "unchanged"
                };
                lines.push(format!("  Run test ({state})  {}", echoed(path)));
            }
            omitted += tests.len().saturating_sub(cap);
            if reach.cut > 0 {
                lines.push(format!("  {} caller names not followed", reach.cut));
            }
        }
        if measured.rows.is_empty() {
            lines.push("No changed source definitions found".into());
        }
        if measured.rows.len() > ROWS_MAX {
            lines.push(format!(
                "{} definitions omitted",
                measured.rows.len() - ROWS_MAX
            ));
        }
        if omitted > 0 {
            lines.push(format!("{omitted} sites or test files omitted"));
        }
        lines.push(
            "Indirect tests are inferred by name. Deleted symbols and dynamic calls may be missed."
                .into(),
        );
        Ok(Verdict {
            text: measured.unsearched.after(lines.join("\n")),
            breaches: measured.shapes.iter().flat_map(limits::breaches).collect(),
        })
    }
}
