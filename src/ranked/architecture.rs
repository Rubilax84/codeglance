//! Directory-level graph inferred from references to unique exports in scope.
use super::{BYTES_PER_TOKEN, COMMON_FLOOR, COMMON_SHARE, Ranked};
use crate::named::Naming;
use crate::shown::echoed;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(dir, _)| dir)
}

#[derive(Default)]
struct Module<'a> {
    files: usize,
    entry: Option<&'a str>,
    exports: Vec<&'a str>,
    targets: BTreeSet<&'a str>,
    incoming: BTreeSet<&'a str>,
}

pub(crate) fn render(files: &[Ranked<'_>], naming: &Naming, budget: usize) -> String {
    let mut modules = BTreeMap::<_, Module>::new();
    let mut counts = BTreeMap::new();
    let mut paths = BTreeSet::new();
    for file in files {
        paths.insert(file.path);
        let m = modules.entry(directory(file.path)).or_default();
        m.files += 1;
        let base = file.path.rsplit('/').next().unwrap_or_default();
        if matches!(
            base,
            "main.rs"
                | "main.go"
                | "__main__.py"
                | "main.py"
                | "index.ts"
                | "index.js"
                | "lib.rs"
                | "mod.rs"
        ) || file.outline.symbols.iter().any(|s| s.name == "main")
        {
            m.entry.get_or_insert(base);
        }
        for s in &file.symbols {
            *counts.entry(&s.name).or_insert(0usize) += 1;
            if m.exports.len() < 3 {
                m.exports.push(&s.name);
            }
        }
    }
    let common = COMMON_FLOOR.max(naming.code_files() / COMMON_SHARE);
    for file in files {
        let target = directory(file.path);
        for symbol in &file.symbols {
            if counts[&symbol.name] != 1 {
                continue;
            }
            let callers: Vec<_> = naming
                .other_files(&symbol.name, file.path)
                .take(common + 1)
                .collect();
            if callers.len() > common {
                continue;
            }
            for path in callers.into_iter().filter(|p| paths.contains(p)) {
                let from = directory(path);
                if from != target {
                    modules.get_mut(from).unwrap().targets.insert(target);
                    modules.get_mut(target).unwrap().incoming.insert(from);
                }
            }
        }
    }
    let mut rows: Vec<_> = modules.into_iter().collect();
    rows.sort_by_key(|(dir, m)| (Reverse(m.incoming.len()), m.entry.is_none(), *dir));
    let mut output = format!(
        "{} directories | probable entries and dependencies by export name",
        rows.len()
    );
    let limit = budget.saturating_mul(BYTES_PER_TOKEN);
    let mut omitted = 0;
    for (dir, m) in rows {
        let mut line = format!(
            "\n{} ({} file{}, {} incoming)",
            echoed(dir),
            m.files,
            if m.files == 1 { "" } else { "s" },
            m.incoming.len()
        );
        if let Some(e) = m.entry {
            line.push_str(&format!(" entry {}", echoed(e)));
        }
        if !m.targets.is_empty() {
            line.push_str(" -> ");
            line.push_str(
                &m.targets
                    .iter()
                    .take(5)
                    .map(|s| echoed(s))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            if m.targets.len() > 5 {
                line.push_str(&format!(" +{}", m.targets.len() - 5));
            }
        }
        if !m.exports.is_empty() {
            line.push_str(&format!(
                " | {}",
                m.exports
                    .iter()
                    .map(|s| echoed(s))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if output.len() + line.len() + 32 <= limit {
            output.push_str(&line);
        } else {
            omitted += 1;
        }
    }
    if omitted > 0 {
        output.push_str(&format!("\n{omitted} directories omitted"));
    }
    output
}
