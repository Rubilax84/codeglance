//! What a definition's body uses, judged as `uses` judges it: the other way
//! round, from the user to what it names, in the user's file alone.

use super::away::Away;
use super::evidence::names_judged;
use super::uses::Found;
use super::{Imports, Row, impact, row, uses};
use crate::body::Body;
use crate::find::{self, Definition};
use crate::named::words;
use crate::outlines::Outlines;
use crate::regions::CodeRegions;
use crate::repo::Repo;
use anyhow::Result;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Links<'a> {
    repo: &'a Repo,
    outlines: &'a Outlines,
    regions: &'a CodeRegions,
    /// Read when first asked for, then kept: every body asks the same.
    away: OnceCell<Away>,
}

impl<'a> Links<'a> {
    pub fn new(repo: &'a Repo, outlines: &'a Outlines, regions: &'a CodeRegions) -> Links<'a> {
        Links {
            repo,
            outlines,
            regions,
            away: OnceCell::new(),
        }
    }

    /// The definitions `body` uses, in the order it names them. Each must
    /// be local or imported, itself or by its type, and the only one of its
    /// name that is.
    pub fn dependencies(&self, body: &Body) -> Result<Vec<Definition>> {
        let root = &body.definition;
        let names: BTreeSet<&str> = body
            .lines
            .iter()
            .flat_map(|line| words(line).map(|(_, name)| name))
            .collect();
        let found = self.find(&names, [root.path.as_str()])?;
        let Some(facts) = found.files.get(&root.path) else {
            return Ok(Vec::new());
        };
        let imports = Imports::standard(self.repo, self.regions);
        let reached = |path: &str| path == root.path || imports.imports(&root.path, facts, path);
        let mut by_name = BTreeMap::<String, Vec<Definition>>::new();
        for (path, _) in self
            .repo
            .files()
            .filter(|(path, _)| self.outlines.defines(path) && reached(path))
        {
            for d in find::matches("", path, &self.outlines.of(self.repo, path)?.symbols) {
                // An `impl` goes by its type's name and is no second type.
                if d != *root && !d.kind.is_container() && names.contains(d.name.as_str()) {
                    by_name.entry(d.name.clone()).or_default().push(d);
                }
            }
        }
        let mut files = BTreeSet::from([root.path.as_str()]);
        for (member, homes) in self.away()?.members() {
            if names.contains(member.name.as_str())
                && !reached(&member.path)
                && homes.iter().any(|home| reached(home))
            {
                files.insert(&member.path);
                files.extend(homes.iter().map(String::as_str));
                by_name
                    .entry(member.name.clone())
                    .or_default()
                    .push(member.clone());
            }
        }
        // A method called on a value is judged by its type too, which the
        // body may never name.
        let judged = by_name.values().flatten().flat_map(names_judged).collect();
        let found = self.find(&judged, files)?;
        let mut links = BTreeMap::new();
        for candidates in by_name.values() {
            let mut rows: Vec<_> = candidates
                .iter()
                .map(|d| row(d, &found, &imports, None))
                .collect();
            impact::demote_ambiguous(&mut rows, &found);
            let mut matched = rows
                .iter()
                .filter_map(|row| Some((used_at(row, root)?, &row.definition)));
            if let Some((line, d)) = matched.next()
                && matched.next().is_none()
            {
                links.insert((line, d.path.clone(), d.line), d.clone());
            }
        }
        Ok(links.into_values().collect())
    }

    /// Whether `source`, itself no test, uses `target`.
    pub fn uses(&self, source: &Definition, target: &Definition) -> Result<bool> {
        let mut files = BTreeSet::from([source.path.as_str()]);
        if target.parent.is_some() {
            let mut homes = self.away()?.homes(target).peekable();
            if homes.peek().is_some() {
                files.insert(&target.path);
                files.extend(homes);
            }
        }
        let found = self.find(&names_judged(target).collect(), files)?;
        let imports = Imports::standard(self.repo, self.regions);
        let mut row = row(target, &found, &imports, None);
        row.tests.confirmed.clear();
        Ok(used_at(&row, source).is_some())
    }

    fn find<'p>(
        &self,
        names: &BTreeSet<&str>,
        files: impl IntoIterator<Item = &'p str>,
    ) -> Result<Found> {
        uses::find_in(self.repo, self.outlines, self.regions, names, files)
    }

    fn away(&self) -> Result<&Away> {
        if let Some(away) = self.away.get() {
            return Ok(away);
        }
        let read = Away::read(self.repo, self.outlines)?;
        Ok(self.away.get_or_init(|| read))
    }
}

/// The first line of `user` that uses the definition of `row`.
fn used_at(row: &Row, user: &Definition) -> Option<usize> {
    row.used
        .confirmed
        .iter()
        .chain(&row.tests.confirmed)
        .find(|place| place.path == user.path && (user.line..=user.end_line).contains(&place.line))
        .map(|place| place.line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::MemoryCache;
    use crate::outline::Outliners;
    use crate::regions::MemoryRegions;
    use std::path::PathBuf;
    use std::process::Command;

    const LIB: (&str, &str) = (
        "src/lib.rs",
        "pub mod cart;\npub mod other;\npub mod till;\n",
    );
    const CART: (&str, &str) = (
        "src/cart/mod.rs",
        "mod sum;\npub struct Cart;\nimpl Cart {\n    pub fn own(&self) {}\n}\npub fn fee() {}\n",
    );
    const SUM: (&str, &str) = (
        "src/cart/sum.rs",
        "use super::{Cart, fee};\nimpl Cart {\n    pub fn total(&self) {\n        fee();\n    }\n}\n",
    );
    const TILL: &str = "use crate::cart::Cart;\npub fn pay(cart: &Cart) {\n    cart.total();\n    cart.own();\n}\npub fn idle(cart: &Cart) {}\n";

    struct Shop {
        _dir: tempfile::TempDir,
        repo: Repo,
        outlines: Outlines,
        regions: CodeRegions,
    }

    impl Shop {
        fn of(files: &[(&str, &str)]) -> Shop {
            let dir = tempfile::tempdir().unwrap();
            for (path, text) in files {
                let file: PathBuf = dir.path().join(path);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            let made = Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(["init", "-q"])
                .status()
                .unwrap();
            assert!(made.success());
            Shop {
                repo: Repo::scan(dir.path().canonicalize().unwrap()).unwrap(),
                _dir: dir,
                outlines: Outlines::new(Box::new(MemoryCache::default()), Outliners::code()),
                regions: CodeRegions::new(Box::new(MemoryRegions::default()), Outliners::code()),
            }
        }

        fn definition(&self, path: &str, name: &str) -> Definition {
            let outline = self.outlines.of(&self.repo, path).unwrap();
            let mut all = find::matches(name, path, &outline.symbols).into_iter();
            all.find(|d| d.name == name).unwrap()
        }

        fn dependencies(&self, path: &str, name: &str) -> Vec<String> {
            let bytes = self.repo.read(path).unwrap();
            let body = Body::cut(self.definition(path, name), &bytes);
            Links::new(&self.repo, &self.outlines, &self.regions)
                .dependencies(&body)
                .unwrap()
                .iter()
                .map(|d| format!("{}:{}", d.path, d.name))
                .collect()
        }

        fn uses(&self, source: (&str, &str), target: (&str, &str)) -> bool {
            Links::new(&self.repo, &self.outlines, &self.regions)
                .uses(
                    &self.definition(source.0, source.1),
                    &self.definition(target.0, target.1),
                )
                .unwrap()
        }
    }

    #[test]
    fn a_body_depends_on_a_method_written_away_from_its_type() {
        let shop = Shop::of(&[LIB, CART, SUM, ("src/till.rs", TILL)]);
        assert_eq!(
            shop.dependencies("src/till.rs", "pay"),
            [
                "src/cart/mod.rs:Cart",
                "src/cart/sum.rs:total",
                "src/cart/mod.rs:own"
            ]
        );
        assert_eq!(
            shop.dependencies("src/till.rs", "idle"),
            ["src/cart/mod.rs:Cart"]
        );
    }

    #[test]
    fn a_method_away_from_a_type_of_the_same_name_elsewhere_is_no_dependency() {
        let other = ("src/other.rs", "pub struct Cart;\n");
        let till = TILL.replace("cart::Cart", "other::Cart");
        let shop = Shop::of(&[LIB, CART, SUM, other, ("src/till.rs", &till)]);
        assert_eq!(
            shop.dependencies("src/till.rs", "pay"),
            ["src/other.rs:Cart"]
        );
        assert!(!shop.uses(("src/till.rs", "pay"), ("src/cart/sum.rs", "total")));
    }

    #[test]
    fn a_method_beside_the_body_in_an_impl_away_counts_once() {
        let sum = SUM.1.replace(
            "        fee();\n    }\n",
            "        fee();\n    }\n    pub fn twice(&self) {\n        self.total();\n    }\n",
        );
        let shop = Shop::of(&[LIB, CART, (SUM.0, &sum)]);
        assert_eq!(
            shop.dependencies("src/cart/sum.rs", "twice"),
            ["src/cart/sum.rs:total"]
        );
    }

    #[test]
    fn a_line_of_another_file_is_never_the_body_s_own() {
        // `fee()` is on line 4 of `sum.rs`, inside the lines of `pay` here,
        // which names it in a comment only.
        let till = "use crate::cart::{Cart, fee};\npub fn pay(cart: &Cart) {\n    cart.total(); // no fee\n    let _ = 1;\n}\n";
        let shop = Shop::of(&[LIB, CART, SUM, ("src/till.rs", till)]);
        assert_eq!(
            shop.dependencies("src/till.rs", "pay"),
            ["src/cart/mod.rs:Cart", "src/cart/sum.rs:total"]
        );
        assert_eq!(
            shop.dependencies("src/cart/sum.rs", "total"),
            ["src/cart/mod.rs:fee"]
        );
    }

    #[test]
    fn a_call_on_a_value_uses_the_method_wherever_its_impl_is() {
        let shop = Shop::of(&[LIB, CART, SUM, ("src/till.rs", TILL)]);
        let (pay, idle) = (("src/till.rs", "pay"), ("src/till.rs", "idle"));
        assert!(shop.uses(pay, ("src/cart/mod.rs", "own")));
        assert!(shop.uses(pay, ("src/cart/sum.rs", "total")));
        assert!(!shop.uses(idle, ("src/cart/sum.rs", "total")));
        assert!(!shop.uses(idle, ("src/cart/mod.rs", "own")));
        let total = ("src/cart/sum.rs", "total");
        assert!(shop.uses(total, ("src/cart/mod.rs", "fee")), "a function");
    }

    #[test]
    fn a_test_s_use_is_a_dependency_but_ranks_nothing() {
        let tested = "use crate::cart::Cart;\n#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn pays() {\n        Cart.own();\n    }\n}\n";
        let shop = Shop::of(&[LIB, CART, SUM, ("src/till.rs", tested)]);
        let deps = shop.dependencies("src/till.rs", "pays");
        assert!(deps.contains(&"src/cart/mod.rs:own".to_owned()), "{deps:?}");
        assert!(!shop.uses(("src/till.rs", "pays"), ("src/cart/mod.rs", "own")));
    }
}
