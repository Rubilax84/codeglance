//! Advisory checks on current definitions. An unchanged caller may already
//! satisfy the contract, and a test reference does not prove coverage.
use super::{CHAIN_DEPTH_MAX, ROWS_MAX, Review, Verdict, heritage::Heritage, impact, limits};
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
        // The same evidence-backed graph as `--impact`: a bare name match in
        // an unrelated file must not pull in its tests.
        let graph = impact::walk(
            &measured.repo,
            &self.outlines,
            &self.regions,
            measured.rows.clone(),
            depth.clamp(1, CHAIN_DEPTH_MAX),
        )?;
        let mut heritage = Heritage::default();
        let mut lines = vec![format!(
            "Change checklist against {} (advisory, current definitions only)",
            echoed(reference)
        )];
        let mut omitted = 0;
        let cap = if compact { 2 } else { 5 };
        for (root, row) in measured.rows.iter().take(ROWS_MAX).enumerate() {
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
            let tests = graph.tests_of(root);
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
        if graph.unfollowed() > 0 {
            lines.push(format!(
                "{} unresolved or capped caller sites not followed",
                graph.unfollowed()
            ));
        }
        lines.push(
            "Indirect tests follow callers with same-file or import evidence. Deleted symbols and dynamic calls may be missed."
                .into(),
        );
        Ok(Verdict {
            text: measured.unsearched.after(lines.join("\n")),
            breaches: measured.shapes.iter().flat_map(limits::breaches).collect(),
        })
    }
}
