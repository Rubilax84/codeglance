#![allow(dead_code)]

pub mod hook_run;
pub mod mcp_client;
pub mod review;

use codeglance::cache::MemoryCache;
use codeglance::cache_dir::CacheDir;
use codeglance::embed::Embedder;
use codeglance::index::Index;
use codeglance::lexical::{Lexicon, MemoryTerms, TermCache};
use codeglance::outline::{Outliner, Outliners, Symbol};
use codeglance::outlines::Outlines;
use codeglance::repo::{Repo, SingleRoot};
use codeglance::search::Search;
use codeglance::tools::Tools;
use codeglance::vectors::VectorCache;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tempfile::TempDir;

/// Removes, when dropped, the caches kept for a temporary folder and for
/// each folder right inside it, the repositories a test made there: the
/// tests leave nothing under `$HOME`. Made after the folder, so it is
/// dropped while the folder is still there to be named.
pub struct CacheGone(PathBuf);

impl CacheGone {
    pub fn of(folder: &Path) -> CacheGone {
        CacheGone(folder.to_path_buf())
    }
}

impl Drop for CacheGone {
    fn drop(&mut self) {
        let inside = fs::read_dir(&self.0)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path());
        for root in std::iter::once(self.0.clone()).chain(inside) {
            if let Some(dir) = CacheDir::of(&root).path() {
                let _ = fs::remove_dir_all(dir);
            }
        }
    }
}

impl Drop for TempRepo {
    /// Its caches go with it, so the tests leave nothing under `$HOME`.
    fn drop(&mut self) {
        if let Some(dir) = self.cache().path() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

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

    /// Where its caches are kept, under `$HOME` as for every root; removed
    /// with the repository.
    pub fn cache(&self) -> CacheDir {
        CacheDir::of(&self.root)
    }

    /// The folder `name` of one store among its caches.
    pub fn cache_folder(&self, name: &str) -> PathBuf {
        self.cache()
            .folder(name)
            .expect("HOME is set for the tests")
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
    fn grammar(&self) -> Option<tree_sitter::Language> {
        self.inner.grammar()
    }
}

pub fn counting_outlines(parses: &Arc<AtomicUsize>) -> Outlines {
    use codeglance::outline::{JavaScript, Rust, Tsx, TypeScript};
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
        wrap(Box::new(Rust)),
    ]);
    Outlines::new(Box::new(MemoryCache::default()), outliners)
}

/// How many levels of symbols `symbols` hold, one inside another.
pub fn depth(symbols: &[Symbol]) -> usize {
    symbols
        .iter()
        .map(|symbol| 1 + depth(&symbol.children))
        .max()
        .unwrap_or(0)
}

/// `open` `levels` times, then `close` as often: a file nested that deep.
pub fn nested(open: &str, close: &str, levels: usize) -> String {
    format!("{}{}", open.repeat(levels), close.repeat(levels))
}

/// Far past `MOST_NESTED`, and deep enough to end the stack of a walk with
/// no limit.
pub const FAR_TOO_DEEP: usize = 20_000;

pub fn count(parses: &Arc<AtomicUsize>) -> usize {
    parses.load(Ordering::SeqCst)
}

pub const FAKE_DIMS: usize = 32;

/// Vectors from the words of a text, hashed into buckets: a question
/// lands closest to the code that shares its words. Counts what it embeds.
pub struct FakeEmbedder {
    pub id: String,
    pub fail: bool,
    /// How long one embedding of code takes, to run a search out of budget.
    delay: Duration,
    texts: AtomicUsize,
    calls: AtomicUsize,
    queries: AtomicUsize,
}

impl FakeEmbedder {
    pub fn new(id: &str) -> Arc<FakeEmbedder> {
        Arc::new(FakeEmbedder {
            id: id.to_owned(),
            fail: false,
            delay: Duration::ZERO,
            texts: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            queries: AtomicUsize::new(0),
        })
    }

    pub fn failing() -> Arc<FakeEmbedder> {
        Arc::new(FakeEmbedder {
            fail: true,
            ..Arc::into_inner(FakeEmbedder::new("broken")).unwrap()
        })
    }

    /// One whose every embedding of code takes `delay`.
    pub fn slow(delay: Duration) -> Arc<FakeEmbedder> {
        Arc::new(FakeEmbedder {
            delay,
            ..Arc::into_inner(FakeEmbedder::new("slow")).unwrap()
        })
    }

    /// How many code texts were embedded so far.
    pub fn texts(&self) -> usize {
        self.texts.load(Ordering::SeqCst)
    }

    /// How many times code was embedded, whatever the number of texts.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn queries(&self) -> usize {
        self.queries.load(Ordering::SeqCst)
    }
}

pub fn bag_of_words(text: &str) -> Vec<f32> {
    let mut vector = vec![0.0f32; FAKE_DIMS];
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| word.len() > 2)
    {
        let hash = word
            .to_ascii_lowercase()
            .bytes()
            .fold(2166136261u32, |h, b| {
                (h ^ u32::from(b)).wrapping_mul(16777619)
            });
        vector[hash as usize % FAKE_DIMS] += 1.0;
    }
    let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm == 0.0 {
        vector[0] = 1.0;
    } else {
        vector.iter_mut().for_each(|x| *x /= norm);
    }
    vector
}

impl Embedder for FakeEmbedder {
    fn id(&self) -> &str {
        &self.id
    }
    fn dims(&self) -> usize {
        FAKE_DIMS
    }
    fn embed_code(&self, texts: &[&str]) -> anyhow::Result<Vec<Vec<f32>>> {
        if self.fail {
            anyhow::bail!("the fake model is broken");
        }
        std::thread::sleep(self.delay);
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.texts.fetch_add(texts.len(), Ordering::SeqCst);
        Ok(texts.iter().map(|text| bag_of_words(text)).collect())
    }
    fn embed_query(&self, query: &str) -> anyhow::Result<Vec<f32>> {
        if self.fail {
            anyhow::bail!("the fake model is broken");
        }
        self.queries.fetch_add(1, Ordering::SeqCst);
        Ok(bag_of_words(query))
    }
}

impl TempRepo {
    /// Search on in-memory outlines and the given vector cache.
    pub fn search(
        &self,
        embedder: Arc<FakeEmbedder>,
        cache: Arc<dyn VectorCache>,
        budget: Duration,
    ) -> Search {
        self.search_with(embedder, cache, Arc::new(MemoryTerms::default()), budget)
    }

    /// Search on in-memory outlines and the given caches.
    pub fn search_with(
        &self,
        embedder: Arc<FakeEmbedder>,
        cache: Arc<dyn VectorCache>,
        terms: Arc<dyn TermCache>,
        budget: Duration,
    ) -> Search {
        let outlines = || Outlines::new(Box::new(MemoryCache::default()), Outliners::code());
        let index = Index::new(outlines(), cache, embedder);
        let lexicon = Lexicon::new(outlines(), terms);
        let source = Box::new(SingleRoot::new(self.root.clone()));
        Search::new(source, index, lexicon, budget)
    }

    /// The blob id git holds for a committed `path`.
    pub fn blob_id(&self, path: &str) -> String {
        self.git(&["rev-parse", &format!("HEAD:{path}")])
            .trim()
            .to_owned()
    }
}

/// One line per symbol: `export? decorator? kind name start-end (name at N)?`,
/// children indented.
pub fn flat_outline(outliner: &dyn Outliner, source: &str) -> Vec<String> {
    fn walk(symbol: &Symbol, depth: usize, out: &mut Vec<String>) {
        let mut line = "  ".repeat(depth);
        if symbol.exported {
            line.push_str("export ");
        }
        if let Some(decorator) = &symbol.decorator {
            line.push_str(decorator);
            line.push(' ');
        }
        line.push_str(&format!(
            "{} {} {}-{}",
            symbol.kind.label(),
            symbol.name,
            symbol.start_line,
            symbol.end_line
        ));
        if let Some(at) = symbol.name_line {
            line.push_str(&format!(" (name at {at})"));
        }
        out.push(line);
        for child in &symbol.children {
            walk(child, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    for symbol in outliner.outline(source).unwrap() {
        walk(&symbol, 0, &mut out);
    }
    out
}
