#![allow(dead_code)]

use codeglance::cache::MemoryCache;
use codeglance::outline::{Outliner, Outliners, Symbol};
use codeglance::outlines::Outlines;
use codeglance::repo::{Repo, SingleRoot};
use codeglance::tools::Tools;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;

/// A git repository built by the test, with git's own config shut out.
pub struct TempRepo {
    dir: TempDir,
    root: PathBuf,
}

impl TempRepo {
    pub fn new() -> TempRepo {
        let dir = tempfile::tempdir().unwrap();
        git_in(dir.path(), &["init", "-q", "-b", "main"]);
        let root = Repo::toplevel(dir.path()).unwrap();
        TempRepo { dir, root }
    }

    /// The canonical top level, as git prints it.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The path the temp dir was made at (on macOS a symlinked alias).
    pub fn made_at(&self) -> &Path {
        self.dir.path()
    }

    pub fn write(&self, path: &str, text: &str) -> &Self {
        let full = self.root.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
        self
    }

    pub fn commit(&self) -> &Self {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--no-verify", "-m", "fixture"]);
        self
    }

    pub fn git(&self, args: &[&str]) -> String {
        git_in(&self.root, args)
    }

    pub fn scan(&self) -> Repo {
        Repo::scan(self.root.clone()).unwrap()
    }

    /// Tools on an in-memory cache, every language counted as it parses.
    pub fn tools(&self) -> (Tools, Arc<AtomicUsize>) {
        let parses = Arc::new(AtomicUsize::new(0));
        let tools = Tools::new(
            Box::new(SingleRoot::new(self.root.clone())),
            counting_outlines(&parses),
        );
        (tools, parses)
    }
}

pub fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// Wraps an outliner to count how often it really parses.
pub struct Counting {
    pub inner: Box<dyn Outliner>,
    pub parses: Arc<AtomicUsize>,
}

impl Outliner for Counting {
    fn language(&self) -> &'static str {
        self.inner.language()
    }
    fn supports(&self, path: &str) -> bool {
        self.inner.supports(path)
    }
    fn outline(&self, source: &str) -> anyhow::Result<Vec<Symbol>> {
        self.parses.fetch_add(1, Ordering::SeqCst);
        self.inner.outline(source)
    }
}

pub fn counting_outlines(parses: &Arc<AtomicUsize>) -> Outlines {
    use codeglance::outline::{JavaScript, Tsx, TypeScript};
    let wrap = |inner: Box<dyn Outliner>| -> Box<dyn Outliner> {
        Box::new(Counting {
            inner,
            parses: parses.clone(),
        })
    };
    let outliners = Outliners::new(vec![
        wrap(Box::new(TypeScript)),
        wrap(Box::new(Tsx)),
        wrap(Box::new(JavaScript)),
    ]);
    Outlines::new(Box::new(MemoryCache::default()), outliners)
}

pub fn count(parses: &Arc<AtomicUsize>) -> usize {
    parses.load(Ordering::SeqCst)
}
