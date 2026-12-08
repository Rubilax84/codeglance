mod support;

use codeglance::cache::MemoryCache;
use codeglance::index::Index;
use codeglance::outline::Outliners;
use codeglance::outlines::Outlines;
use codeglance::repo::SingleRoot;
use codeglance::similar::{
    Changes, FLOOR, Finding, Lines, Report, SHORT_FLOOR, Similar, parse_diff,
};
use codeglance::vectors::{MemoryVectors, VectorCache};
use std::sync::Arc;
use std::time::Duration;
use support::{FakeEmbedder, TempRepo};

const PLENTY: Duration = Duration::from_secs(60);

/// Bodies whose words only their twin shares: the fake embedder puts a
/// chunk closest to the one with the most words in common. Its 32 buckets
/// make collisions likely, so the words (and the names below) were picked
/// to fall in different buckets.
const PARSE: &str = "alpha(); bravo(); charlie(); echo(); golf();";
const PRICE: &str = "kilo(); mike(); lotus(); juliet(); iris();";
const SHIP: &str = "papa(); violet(); heron(); fern(); quebec();";
const LONELY: &str = "zulu(); jade(); pearl(); yankee(); grove();";

fn function(name: &str, body: &str) -> String {
    format!("function {name}() {{\n  {body}\n}}\n")
}

/// A repository with every file indexed, and `similar` over the same cache.
struct Fixture {
    repo: TempRepo,
    embedder: Arc<FakeEmbedder>,
    cache: Arc<MemoryVectors>,
}

impl Fixture {
    fn new(files: &[(&str, String)]) -> Fixture {
        let repo = TempRepo::new();
        for (path, text) in files {
            repo.write(path, text);
        }
        repo.commit();
        let fixture = Fixture {
            repo,
            embedder: FakeEmbedder::new("fake"),
            cache: Arc::new(MemoryVectors::default()),
        };
        fixture.index();
        fixture
    }

    fn index(&self) {
        let cache: Arc<dyn VectorCache> = self.cache.clone();
        let search = self.repo.search(self.embedder.clone(), cache, PLENTY);
        search.index(None, &mut |_, _| {}).unwrap();
    }

    fn similar(&self) -> Similar {
        let outlines = || Outlines::new(Box::new(MemoryCache::default()), Outliners::code());
        let index = Index::new(outlines(), self.cache.clone(), self.embedder.clone());
        let source = Box::new(SingleRoot::new(self.repo.root().to_path_buf()));
        Similar::new(source, outlines(), index)
    }

    fn since(&self, reference: &str) -> Report {
        let changes = Changes::Since(reference.to_owned());
        self.similar().report(&changes).unwrap()
    }

    fn files(&self, paths: &[&str]) -> anyhow::Result<Report> {
        let paths = paths.iter().map(|p| p.to_string()).collect();
        self.similar().report(&Changes::Files(paths))
    }
}

fn names(report: &Report) -> Vec<String> {
    report
        .findings
        .iter()
        .map(|f| format!("{}:{}", f.path, f.span.name))
        .collect()
}

fn neighbours(finding: &Finding) -> Vec<String> {
    finding
        .neighbours
        .iter()
        .map(|hit| format!("{}:{}", hit.path, hit.span.name))
        .collect()
}

fn twins() -> Vec<(&'static str, String)> {
    vec![
        ("src/parse.ts", function("parseLine", PARSE)),
        ("src/price.ts", function("priceJob", PRICE)),
        ("src/ship.ts", function("shipOrder", SHIP)),
        ("README.md", "notes\n".to_owned()),
    ]
}

#[test]
fn a_diff_probes_only_the_chunks_its_hunks_touch() {
    let mut files = twins();
    let class = format!(
        "class Cart {{\n  count() {{\n    {PRICE}\n  }}\n  ship() {{\n    {SHIP}\n  }}\n}}\n"
    );
    files.push(("src/cart.ts", class));
    files.push((
        "src/old.ts",
        format!("{}{}", function("first", PARSE), function("second", PRICE)),
    ));
    let fixture = Fixture::new(&files);
    let repo = &fixture.repo;
    repo.write(
        "src/added.ts",
        format!(
            "{}{}",
            function("kept", "zulu();"),
            function("parseRow", PARSE)
        )
        .as_str(),
    );
    repo.git(&["add", "src/added.ts"]);
    repo.write(
        "src/cart.ts",
        &format!("class Cart {{\n  count() {{\n    {PRICE}\n  }}\n  ship() {{\n    {SHIP} yankee();\n  }}\n}}\n"),
    );
    repo.write("src/old.ts", &function("first", PARSE));
    repo.write("README.md", "notes\nmore notes\n");
    repo.write("src/fresh.ts", &function("freshPrice", PRICE));
    std::os::unix::fs::symlink("parse.ts", repo.root().join("src/link.ts")).unwrap();

    let report = fixture.since("HEAD");
    assert_eq!(
        names(&report),
        [
            "src/added.ts:kept",
            "src/added.ts:parseRow",
            "src/cart.ts:Cart.ship",
            "src/fresh.ts:freshPrice",
        ],
        "a new file and an untracked one are whole, an edited method alone, \
         lines only deleted, a non-TS file and a symlink add nothing"
    );
    let ship = &report.findings[2];
    assert_eq!(neighbours(ship)[0], "src/ship.ts:shipOrder");
}

#[test]
fn a_chunk_overlaps_a_hunk_that_shares_one_line_with_it() {
    let hunk = Lines { start: 4, end: 5 };
    assert!(hunk.overlaps(5, 9) && hunk.overlaps(1, 4) && hunk.overlaps(4, 5));
    assert!(!hunk.overlaps(6, 9) && !hunk.overlaps(1, 3));
}

#[test]
fn a_hunk_header_gives_the_lines_the_file_gained() {
    let diff = "diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n\
                @@ -3,0 +4,2 @@ fn\n+x\n+y\n@@ -9 +11 @@\n-a\n+b\n@@ -20,4 +23,0 @@\n-gone\n\
                diff --git a/b c.ts b/b c.ts\n--- a/b c.ts\t\n+++ b/b c.ts\t\n@@ -1 +1 @@\n-a\n+b\n\
                diff --git a/d.ts b/d.ts\n--- a/d.ts\n+++ /dev/null\n@@ -1,3 +0,0 @@\n-x\n";
    let hunks = parse_diff(diff);
    let lines = |start, end| Lines { start, end };
    assert_eq!(hunks["a.ts"], [lines(4, 5), lines(11, 11)]);
    assert_eq!(hunks["b c.ts"], [lines(1, 1)]);
    assert!(!hunks.contains_key("d.ts"), "a deleted file gains nothing");
    assert_eq!(hunks.len(), 2);
}

#[test]
fn neighbours_come_from_other_files_and_never_from_tests() {
    let mut files = twins();
    files.push((
        "src/again.ts",
        format!("{}{}", function("parseA", PARSE), function("parseB", PARSE)),
    ));
    files.push(("src/parse.spec.ts", function("parseSpec", PARSE)));
    files.push(("src/__tests__/helper.ts", function("parseHelper", PARSE)));
    let fixture = Fixture::new(&files);
    let report = fixture.files(&["src/again.ts"]).unwrap();
    for finding in &report.findings {
        assert_eq!(neighbours(finding), ["src/parse.ts:parseLine"]);
    }
}

#[test]
fn the_three_closest_files_are_listed_best_first_one_chunk_each() {
    let words = ["alpha", "bravo", "charlie", "echo", "golf", "kilo"];
    let body = |n: usize| {
        let mut calls: Vec<String> = words[..n].iter().map(|w| format!("{w}();")).collect();
        calls.extend(["mike();".into(), "lotus();".into()]);
        calls.join(" ")
    };
    let four = format!(
        "{}{}",
        function("grove", &body(4)),
        function("zulu", &body(4))
    );
    let files = vec![
        ("src/probe.ts", function("jade", &body(6))),
        ("src/five.ts", function("pearl", &body(5))),
        ("src/four.ts", four),
        ("src/three.ts", function("yankee", &body(3))),
        ("src/two.ts", function("violet", &body(2))),
    ];
    let fixture = Fixture::new(&files);
    let report = fixture.files(&["src/probe.ts"]).unwrap();
    let found = &report.findings[0];
    assert_eq!(
        neighbours(found),
        [
            "src/five.ts:pearl",
            "src/four.ts:grove",
            "src/three.ts:yankee"
        ]
    );
    let scores: Vec<f32> = found.neighbours.iter().map(|hit| hit.score).collect();
    assert!(scores.windows(2).all(|w| w[0] >= w[1]), "{scores:?}");
}

#[test]
fn a_chunk_with_nothing_above_the_floor_lists_nothing() {
    let fixture = Fixture::new(&twins());
    fixture
        .repo
        .write("src/lonely.ts", &function("lonely", LONELY));
    let report = fixture.files(&["src/lonely.ts"]).unwrap();
    assert_eq!(names(&report), ["src/lonely.ts:lonely"]);
    assert!(report.findings[0].neighbours.is_empty());
    let text = fixture
        .similar()
        .similar(&Changes::Files(vec!["src/lonely.ts".into()]));
    assert_eq!(
        text.unwrap(),
        format!("nothing similar (cos {FLOOR:.2} or more) to the 1 chunk")
    );
    std::fs::remove_file(fixture.repo.root().join("src/lonely.ts")).unwrap();
    fixture.repo.write(
        "src/lonely2.ts",
        &format!(
            "{}{}",
            function("lonely", LONELY),
            function("lonelyToo", LONELY)
        ),
    );
    let two = fixture
        .similar()
        .similar(&Changes::Files(vec!["src/lonely2.ts".into()]));
    assert_eq!(
        two.unwrap(),
        format!("nothing similar (cos {FLOOR:.2} or more) to any of 2 chunks")
    );
    let twin = fixture.files(&["src/parse.ts"]).unwrap();
    assert!(
        twin.findings[0].neighbours.is_empty(),
        "no other file shares its words"
    );
}

#[test]
fn the_output_is_one_block_per_chunk_with_its_neighbours() {
    let mut files = twins();
    files.push(("src/parse2.ts", function("parseAgain", PARSE)));
    let fixture = Fixture::new(&files);
    let text = fixture
        .similar()
        .similar(&Changes::Files(vec!["src/parse2.ts".into()]))
        .unwrap();
    assert_eq!(
        text,
        "src/parse2.ts\n  1-3 parseAgain\n    0.86 ./parse.ts:1-3 parseLine"
    );
}

#[test]
fn a_cached_probe_is_not_embedded_again_and_a_new_one_is_not_cached() {
    let fixture = Fixture::new(&twins());
    let (before, calls) = (fixture.embedder.texts(), fixture.embedder.calls());
    fixture.files(&["src/parse.ts"]).unwrap();
    assert_eq!(
        fixture.embedder.calls(),
        calls,
        "indexed: the model is not called"
    );

    fixture
        .repo
        .write("src/new.ts", &function("parseNew", PARSE));
    let report = fixture.files(&["src/new.ts"]).unwrap();
    assert_eq!(fixture.embedder.texts(), before + 1);
    assert_eq!(
        report.unindexed, 0,
        "a probed file is not counted as unindexed"
    );
    let sha = fixture.repo.git(&["hash-object", "src/new.ts"]);
    let space = format!("fake.chunks{}", codeglance::chunk::CHUNKER_VERSION);
    assert!(
        fixture.cache.get(&space, sha.trim()).is_none(),
        "nothing written"
    );
}

#[test]
fn files_not_embedded_yet_are_counted_and_skipped() {
    let fixture = Fixture::new(&twins());
    fixture
        .repo
        .write("src/later.ts", &function("parseLater", PARSE));
    fixture
        .repo
        .write("src/probe.ts", &function("parseProbe", PARSE));
    let report = fixture.files(&["src/probe.ts"]).unwrap();
    assert_eq!(report.unindexed, 1);
    assert_eq!(neighbours(&report.findings[0]), ["src/parse.ts:parseLine"]);
    let text = fixture
        .similar()
        .similar(&Changes::Files(vec!["src/probe.ts".into()]))
        .unwrap();
    assert!(
        text.ends_with("1 file not indexed yet: run `codeglance index`"),
        "{text}"
    );
    fixture
        .repo
        .write("src/later2.ts", &function("parseLater", PARSE));
    let probe = Changes::Files(vec!["src/probe.ts".into()]);
    let text = fixture.similar().similar(&probe).unwrap();
    assert!(
        text.ends_with("\n2 files not indexed yet: run `codeglance index`"),
        "{text}"
    );
}

#[test]
fn a_file_outside_every_repository_is_read_as_given() {
    let fixture = Fixture::new(&twins());
    let outside = tempfile::tempdir().unwrap();
    let snippet = outside.path().join("snippet.ts");
    std::fs::write(&snippet, function("guessPrice", PRICE)).unwrap();
    let path = snippet.to_str().unwrap();
    let report = fixture.files(&[path]).unwrap();
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].path, path);
    assert_eq!(neighbours(&report.findings[0]), ["src/price.ts:priceJob"]);
}

#[test]
fn a_path_git_does_not_know_inside_a_repository_is_refused() {
    let fixture = Fixture::new(&twins());
    let repo = &fixture.repo;
    repo.write(".gitignore", "secret.ts\n").commit();
    repo.write("secret.ts", &function("parseSecret", PARSE));
    let inside = repo.root().join("secret.ts");
    for path in ["secret.ts", inside.to_str().unwrap()] {
        let error = fixture.files(&[path]).unwrap_err().to_string();
        assert!(error.contains("git knows here"), "{path}: {error}");
    }
    let other = TempRepo::new();
    other.write("theirs.ts", &function("parseTheirs", PARSE));
    let theirs = other.root().join("theirs.ts");
    let error = fixture.files(&[theirs.to_str().unwrap()]).unwrap_err();
    assert!(error.to_string().contains("in a git repository"), "{error}");
    let missing = fixture.files(&["/nowhere/missing.ts"]).unwrap_err();
    assert!(missing.to_string().contains("neither in the repository"));
}

#[test]
fn a_ref_that_git_would_read_as_an_option_is_refused() {
    let fixture = Fixture::new(&twins());
    for reference in ["-p", "--output=/tmp/x", "  -x", ""] {
        let changes = Changes::Since(reference.to_owned());
        let error = fixture.similar().report(&changes).unwrap_err().to_string();
        assert!(error.contains("is not a git ref"), "{reference}: {error}");
    }
    let changes = Changes::Since("no-such-branch".to_owned());
    let error = fixture.similar().report(&changes).unwrap_err().to_string();
    assert!(error.contains("not a commit"), "{error}");
}

#[test]
fn a_directory_probes_every_source_file_under_it() {
    let mut files = twins();
    files.push(("lib/a.ts", function("parseA", PARSE)));
    files.push(("lib/b.ts", function("priceB", PRICE)));
    files.push(("lib/notes.md", "parse\n".to_owned()));
    let fixture = Fixture::new(&files);
    let report = fixture.files(&["lib"]).unwrap();
    assert_eq!(names(&report), ["lib/a.ts:parseA", "lib/b.ts:priceB"]);
}

#[test]
fn a_file_that_is_not_source_is_not_probed() {
    let fixture = Fixture::new(&twins());
    assert!(fixture.files(&["README.md"]).unwrap().findings.is_empty());
    let text = fixture
        .similar()
        .similar(&Changes::Files(vec!["README.md".into()]));
    assert_eq!(
        text.unwrap(),
        "no chunk of code to compare (TypeScript, JavaScript, Rust, Python, Go, Java, Vue, Svelte or Astro)"
    );
    let outside = tempfile::tempdir().unwrap();
    let notes = outside.path().join("notes.md");
    std::fs::write(&notes, "parse\n").unwrap();
    let error = fixture.files(&[notes.to_str().unwrap()]).unwrap_err();
    assert!(
        error.to_string().contains("outside the repository"),
        "{error}"
    );
}

#[test]
fn only_a_regular_file_of_sane_size_is_read_from_outside() {
    let fixture = Fixture::new(&twins());
    let outside = tempfile::tempdir().unwrap();
    let dir = outside.path().join("folder.ts");
    std::fs::create_dir(&dir).unwrap();
    let link = outside.path().join("link.ts");
    let real = outside.path().join("real.ts");
    std::fs::write(&real, function("guessPrice", PRICE)).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    for path in [&dir, &link] {
        let error = fixture.files(&[path.to_str().unwrap()]).unwrap_err();
        assert!(error.to_string().contains("not a regular file"), "{error}");
    }
    let big = outside.path().join("big.ts");
    let size = codeglance::outlines::MAX_PARSE_BYTES + 1;
    std::fs::write(&big, "x".repeat(size)).unwrap();
    let error = fixture.files(&[big.to_str().unwrap()]).unwrap_err();
    assert!(error.to_string().contains("larger than"), "{error}");
}

#[test]
fn a_committed_change_is_read_from_the_cache_and_still_cut_to_its_hunks() {
    let class = |extra: &str| {
        format!(
            "class Cart {{\n  count() {{\n    {PRICE}\n  }}\n  ship() {{\n    {SHIP}{extra}\n  }}\n}}\n"
        )
    };
    let mut files = twins();
    files.push(("src/cart.ts", class("")));
    let fixture = Fixture::new(&files);
    fixture
        .repo
        .write("src/cart.ts", &class(" zulu();"))
        .commit();
    fixture.index();
    fixture
        .repo
        .write("src/a_new.ts", &function("parseNew", PARSE));
    let calls = fixture.embedder.calls();
    let report = fixture.since("HEAD~1");
    assert_eq!(
        names(&report),
        ["src/a_new.ts:parseNew", "src/cart.ts:Cart.ship"],
        "in path order, whichever was cached"
    );
    assert_eq!(
        fixture.embedder.calls(),
        calls + 1,
        "only the new file is embedded"
    );
    assert_eq!(neighbours(&report.findings[1])[0], "src/ship.ts:shipOrder");
}

#[test]
fn test_files_are_never_probed_unless_named_from_outside() {
    let fixture = Fixture::new(&twins());
    let repo = &fixture.repo;
    repo.write("src/again.spec.ts", &function("parseSpec", PARSE));
    repo.write("src/fixtures/rows.ts", &function("parseFixture", PARSE));
    repo.write("src/again.ts", &function("parseAgain", PARSE));
    let report = fixture.since("HEAD");
    assert_eq!(
        names(&report),
        ["src/again.ts:parseAgain"],
        "a spec in the diff is skipped"
    );
    let named = fixture
        .files(&["src/again.spec.ts", "src/fixtures"])
        .unwrap();
    assert!(
        named.findings.is_empty(),
        "nor when named inside the repository"
    );
    let outside = tempfile::tempdir().unwrap();
    let spec = outside.path().join("snippet.spec.ts");
    std::fs::write(&spec, function("guessPrice", PRICE)).unwrap();
    let report = fixture.files(&[spec.to_str().unwrap()]).unwrap();
    assert_eq!(neighbours(&report.findings[0]), ["src/price.ts:priceJob"]);
}

#[test]
fn a_one_line_chunk_lists_only_a_near_copy() {
    let short = |name: &str, items: &str| format!("export const {name} = [{items}];\n");
    let probe = "alpha, alpha, alpha, alpha, bravo, charlie";
    let mut files = twins();
    files.push((
        "src/close.ts",
        short("pearl", "alpha, alpha, bravo, charlie, mike"),
    ));
    let fixture = Fixture::new(&files);
    fixture.repo.write("src/probe.ts", &short("jade", probe));
    let report = fixture.files(&["src/probe.ts"]).unwrap();
    assert!(
        report.findings[0].neighbours.is_empty(),
        "cos 0.82 to src/close.ts and 0.50 to parseLine are not enough for one line"
    );
    fixture.repo.write("src/copy.ts", &short("pearl", probe));
    fixture.index();
    let report = fixture.files(&["src/probe.ts"]).unwrap();
    let found = &report.findings[0];
    assert_eq!(neighbours(found), ["src/copy.ts:pearl"]);
    assert!(found.neighbours[0].score >= SHORT_FLOOR);
}

#[test]
fn the_standard_similar_compares_no_document() {
    let repo = TempRepo::new();
    repo.write("a.ts", &function("save", "return 1;"))
        .write("guide.md", "# Save\n\n1. Save it\n   twice\n")
        .commit();
    let similar = Similar::standard(repo.root().to_path_buf(), FakeEmbedder::new("fake"));
    let answer = similar
        .similar(&Changes::Files(vec!["guide.md".into()]))
        .unwrap();
    assert!(
        answer.starts_with(
            "no chunk of code to compare (TypeScript, JavaScript, Rust, Python, Go, Java, Vue, Svelte or Astro)\n",
        ),
        "{answer}"
    );
}
