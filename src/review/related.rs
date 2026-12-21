//! Add probable companions separately from the confirmed reference graph.
//! Only look up known paths. A configuration file's contents stay private.
use super::{Row, heritage::Heritage};
use crate::{repo::Repo, shown::echoed};
use std::collections::BTreeSet;

pub(super) fn companions(repo: &Repo, root: &Row, contracts: &[Row]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut shown = BTreeSet::from([root.definition.path.as_str()]);
    let mut heritage = Heritage::default();
    for contract in contracts {
        for p in contract.used.confirmed.iter().take(24) {
            if let Some(relation) = heritage.relation(repo, &contract.definition, p)
                && shown.insert(p.path.as_str())
            {
                lines.push(format!(
                    "{} {relation}  {}:{}",
                    echoed(&contract.definition.name),
                    echoed(&p.path),
                    p.line
                ));
                if lines.len() == 3 {
                    break;
                }
            }
        }
        if lines.len() == 3 {
            break;
        }
    }
    let path = &root.definition.path;
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let Some((stem, ext)) = file.rsplit_once('.') else {
        return lines;
    };
    let manifests: &[&str] = match ext {
        "ts" | "tsx" | "js" | "jsx" => &["tsconfig.json", "package.json", "project.json"],
        "rs" => &["Cargo.toml"],
        "py" => &["pyproject.toml", "setup.cfg"],
        "go" => &["go.mod"],
        "java" => &["pom.xml", "build.gradle", "build.gradle.kts"],
        _ => &[],
    };
    let join = |dir: &str, name: &str| {
        if dir.is_empty() {
            name.to_owned()
        } else {
            format!("{dir}/{name}")
        }
    };
    let mut folder = dir;
    while !manifests.is_empty() {
        let mut found = false;
        for name in manifests {
            let candidate = join(folder, name);
            if repo.blob(&candidate).is_some() {
                lines.push(format!("Nearby config  {}", echoed(&candidate)));
                found = true;
            }
        }
        if found || folder.is_empty() {
            break;
        }
        folder = folder.rsplit_once('/').map_or("", |(parent, _)| parent);
    }
    if !crate::search::is_test(path) {
        let names = match ext {
            "ts" | "js" | "tsx" | "jsx" => vec![
                format!("{stem}.test.{ext}"),
                format!("{stem}.spec.{ext}"),
                format!("__tests__/{stem}.test.{ext}"),
            ],
            "py" => vec![format!("test_{stem}.py"), format!("tests/test_{stem}.py")],
            "go" => vec![format!("{stem}_test.go")],
            "java" => vec![format!("{stem}Test.java")],
            _ => vec![],
        };
        for name in names {
            let candidate = join(dir, &name);
            if repo.blob(&candidate).is_some()
                && !root.tests.confirmed.iter().any(|p| p.path == candidate)
            {
                lines.push(format!("Possible test by filename  {}", echoed(&candidate)));
                break;
            }
        }
    }
    lines
}
