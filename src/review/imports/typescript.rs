//! JavaScript and TypeScript: a module is imported by a path relative to
//! the file or by an alias of `tsconfig.base.json`'s `paths`, directly or
//! through barrels that re-export it (`export * from './cart'`).

use super::{Facts, Importer, folder, has_extension};
use crate::nx::read_paths;
use crate::regions::{CodeRegions, Source};
use crate::repo::Repo;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

const EXTENSIONS: &[&str] = &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];
/// What an import leaves off, in the order a bundler tries them.
const SUFFIXES: &[&str] = &[
    "",
    ".ts",
    ".tsx",
    ".js",
    ".jsx",
    ".mjs",
    ".mts",
    ".cjs",
    ".cts",
    "/index.ts",
    "/index.tsx",
    "/index.js",
    "/index.mjs",
];
/// `import './cart.js'` written for TypeScript's output names `cart.ts`.
const COMPILED: &[(&str, &[&str])] = &[(".js", &[".ts", ".tsx"]), (".mjs", &[".mts"])];
/// Barrels passed through at most: a library's index and its parts.
const BARRELS_DEEP: usize = 4;
const WILDCARD: char = '*';

pub struct TypeScript<'a> {
    repo: &'a Repo,
    regions: &'a CodeRegions,
    aliases: BTreeMap<String, Vec<String>>,
    /// The file each (folder, spec) resolves to.
    resolved: RefCell<HashMap<(String, String), Option<String>>>,
    /// Whether each (barrel, file) is passed on; false while it is asked.
    passed: RefCell<HashMap<(String, String), bool>>,
    /// What each barrel re-exports.
    reexports: RefCell<HashMap<String, Vec<Source>>>,
}

impl<'a> TypeScript<'a> {
    pub fn new(repo: &'a Repo, regions: &'a CodeRegions) -> TypeScript<'a> {
        TypeScript {
            repo,
            regions,
            aliases: read_paths(repo).unwrap_or_default(),
            resolved: RefCell::new(HashMap::new()),
            passed: RefCell::new(HashMap::new()),
            reexports: RefCell::new(HashMap::new()),
        }
    }

    /// Whether one of `sources`, written in `from`, is `target`, or a
    /// barrel that passes it on.
    fn reaches(&self, from: &str, sources: &[Source], target: &str, depth: usize) -> bool {
        sources.iter().any(|source| {
            let Some(file) = self.resolve(from, &source.spec) else {
                return false;
            };
            file == target || (depth < BARRELS_DEEP && self.passes_on(&file, target, depth))
        })
    }

    /// Whether the barrel `file` re-exports `target`, itself or through
    /// another; a barrel met again on the way is no answer.
    fn passes_on(&self, file: &str, target: &str, depth: usize) -> bool {
        let key = (file.to_owned(), target.to_owned());
        if let Some(known) = self.passed.borrow().get(&key) {
            return *known;
        }
        self.passed.borrow_mut().insert(key.clone(), false);
        let passed = self.reexports_of(file);
        let answer = self.reaches(file, &passed, target, depth + 1);
        self.passed.borrow_mut().insert(key, answer);
        answer
    }

    fn reexports_of(&self, file: &str) -> Vec<Source> {
        if let Some(known) = self.reexports.borrow().get(file) {
            return known.clone();
        }
        let passed: Vec<Source> = self
            .regions
            .of_path(self.repo, file)
            .map(|regions| regions.sources.into_iter().filter(|s| s.reexport).collect())
            .unwrap_or_default();
        self.reexports
            .borrow_mut()
            .insert(file.to_owned(), passed.clone());
        passed
    }

    fn resolve(&self, from: &str, spec: &str) -> Option<String> {
        let key = (folder(from).to_owned(), spec.to_owned());
        if let Some(known) = self.resolved.borrow().get(&key) {
            return known.clone();
        }
        let file = self
            .bases(from, spec)
            .iter()
            .find_map(|base| self.existing(base));
        self.resolved.borrow_mut().insert(key, file.clone());
        file
    }

    /// The paths `spec` may stand for, before the suffixes are tried.
    fn bases(&self, from: &str, spec: &str) -> Vec<String> {
        if spec.starts_with('.') {
            return vec![normal(&format!("{}/{spec}", folder(from)))];
        }
        let mut bases = Vec::new();
        for (alias, targets) in &self.aliases {
            let rest = match alias.split_once(WILDCARD) {
                Some((head, tail)) => spec
                    .strip_prefix(head)
                    .and_then(|rest| rest.strip_suffix(tail)),
                None => (alias == spec).then_some(""),
            };
            if let Some(rest) = rest {
                bases.extend(
                    targets
                        .iter()
                        .map(|t| normal(&t.replacen(WILDCARD, rest, 1))),
                );
            }
        }
        bases
    }

    fn existing(&self, base: &str) -> Option<String> {
        let known = |path: String| self.repo.blob(&path).is_some().then_some(path);
        let compiled = COMPILED.iter().find_map(|(written, sources)| {
            let stem = base.strip_suffix(written)?;
            sources
                .iter()
                .find_map(|source| known(format!("{stem}{source}")))
        });
        compiled.or_else(|| {
            SUFFIXES
                .iter()
                .find_map(|suffix| known(format!("{base}{suffix}")))
        })
    }
}

impl Importer for TypeScript<'_> {
    fn reads(&self, path: &str) -> bool {
        has_extension(path, EXTENSIONS)
    }

    fn imports(&self, using: &str, facts: &Facts, defining: &str) -> bool {
        self.reaches(using, &facts.sources, defining, 0)
    }
}

/// `a/./b/../c` as `a/c`; a leading `./` and `/` dropped.
fn normal(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_made_plain() {
        assert_eq!(normal("src/app/./../lib/cart"), "src/lib/cart");
        assert_eq!(normal("./libs/x/src/index.ts"), "libs/x/src/index.ts");
        assert_eq!(normal("/cart"), "cart");
    }
}
