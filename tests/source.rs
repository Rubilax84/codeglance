mod support;

use anyhow::Result;
use codeglance::repo::{Repo, RepoSource};
use codeglance::tools::Tools;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use support::{TempRepo, counting_outlines};

/// A source that counts its scans, to show the tools ask it every time.
struct CountingSource {
    root: PathBuf,
    scans: Arc<AtomicUsize>,
}

impl RepoSource for CountingSource {
    fn scan(&self) -> Result<Repo> {
        self.scans.fetch_add(1, Ordering::SeqCst);
        Repo::scan(self.root.clone())
    }
}

#[test]
fn every_tool_call_takes_a_fresh_snapshot_from_its_source() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let scans = Arc::new(AtomicUsize::new(0));
    let source = CountingSource {
        root: repo.root().to_path_buf(),
        scans: scans.clone(),
    };
    let parses = Arc::new(AtomicUsize::new(0));
    let tools = Tools::new(Box::new(source), counting_outlines(&parses));

    assert!(tools.map_file("a.ts").unwrap().contains("a"));
    repo.write("b.ts", "export function bee() {}\n");
    assert!(tools.find_symbol("bee", None).unwrap().contains("b.ts:1"));
    tools.list_projects().unwrap();
    tools.map_project(".", None).unwrap();
    assert_eq!(scans.load(Ordering::SeqCst), 4);
}

#[test]
fn a_failing_source_is_an_error_not_a_panic() {
    struct Broken;
    impl RepoSource for Broken {
        fn scan(&self) -> Result<Repo> {
            anyhow::bail!("no repository here")
        }
    }
    let parses = Arc::new(AtomicUsize::new(0));
    let tools = Tools::new(Box::new(Broken), counting_outlines(&parses));
    let error = tools.map_file("a.ts").unwrap_err();
    assert!(format!("{error:#}").contains("no repository here"));
}
