mod support;

use codeglance::cache::MemoryCache;
use codeglance::chunk::{CHUNKER_VERSION, Span};
use codeglance::embed::Embedder;
use codeglance::index::Index;
use codeglance::lexical::{MemoryTerms, TermCache, WORDS_VERSION};
use codeglance::outline::Outliners;
use codeglance::outlines::Outlines;
use codeglance::search::{Hit, top};
use codeglance::vectors::{FileVectors, MemoryVectors, VectorCache};
use std::sync::Arc;
use std::time::Duration;
use support::{FAKE_DIMS, FakeEmbedder, TempRepo, bag_of_words};

const PLENTY: Duration = Duration::from_secs(60);

fn shop() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(
        "libs/orders/src/orders.ts",
        "export function saveOrder(order) {\n  return database.insert(order);\n}\n",
    )
    .write(
        "libs/orders/src/cart.ts",
        "export class Cart {\n  addItem(item) {\n    this.items.push(item);\n  }\n}\n",
    )
    .write(
        "libs/colors/src/parse.ts",
        "export function parseColor(hex) {\n  return { red: parseInt(hex, 16) };\n}\n",
    )
    .write("README.md", "save order database parse color\n")
    .commit();
    repo
}

fn memory() -> Arc<MemoryVectors> {
    Arc::new(MemoryVectors::default())
}

#[test]
fn the_chunk_sharing_the_question_s_words_ranks_first() {
    let repo = shop();
    let embedder = FakeEmbedder::new("fake");
    let search = repo.search(embedder.clone(), memory(), PLENTY);
    let answer = search
        .search("save the order in the database", None)
        .unwrap();
    let first = answer.lines().next().unwrap();
    assert!(
        first.starts_with("libs/orders/src/orders.ts:1-3  function  saveOrder  "),
        "{answer}"
    );
    let colors = search.search("parse a hex color", None).unwrap();
    assert!(colors.starts_with("libs/colors/src/parse.ts:1-3  function  parseColor  "));
    assert!(colors.contains("libs/orders/src/cart.ts:2-4  method  Cart.addItem  "));
    assert!(
        !answer.contains("README"),
        "only source an outliner reads is embedded"
    );
    assert_eq!(
        embedder.texts(),
        4,
        "saveOrder, Cart, Cart.addItem, parseColor"
    );
}

#[test]
fn a_target_limits_the_search_like_find_symbol() {
    let repo = shop();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let answer = search
        .search("save the order in the database", Some("libs/colors"))
        .unwrap();
    assert!(
        answer.lines().all(|line| line.starts_with("libs/colors/")),
        "{answer}"
    );
    let file = search
        .search("cart item", Some("libs/orders/src/cart.ts"))
        .unwrap();
    assert!(
        file.lines()
            .all(|line| line.starts_with("libs/orders/src/cart.ts:")),
        "{file}"
    );
    assert!(search.search("x", Some("../outside")).is_err());
}

#[test]
fn a_second_search_embeds_only_the_question() {
    let repo = shop();
    let embedder = FakeEmbedder::new("fake");
    let search = repo.search(embedder.clone(), memory(), PLENTY);
    let first = search.search("parse a hex color", None).unwrap();
    let embedded = embedder.texts();
    assert_eq!(search.search("parse a hex color", None).unwrap(), first);
    assert_eq!(embedder.texts(), embedded, "every file was a cache hit");
    assert_eq!(embedder.queries(), 2);
}

#[test]
fn an_edited_file_is_embedded_again_and_only_it() {
    let repo = shop();
    let embedder = FakeEmbedder::new("fake");
    let search = repo.search(embedder.clone(), memory(), PLENTY);
    search.search("anything", None).unwrap();
    let before = embedder.texts();
    repo.write(
        "libs/colors/src/parse.ts",
        "export function parseColor(hex) {}\nexport function mixColors(a, b) {}\n",
    );
    let answer = search.search("mix two colors", None).unwrap();
    assert_eq!(
        embedder.texts(),
        before + 2,
        "only the two chunks of the edited file"
    );
    assert!(
        answer.contains("libs/colors/src/parse.ts:2-2  function  mixColors"),
        "{answer}"
    );
    search.search("mix two colors", None).unwrap();
    assert_eq!(
        embedder.texts(),
        before + 2,
        "kept under the edited content's id"
    );
}

#[test]
fn another_embedder_id_misses_the_vectors_of_the_first() {
    let repo = shop();
    let cache = memory();
    let first = FakeEmbedder::new("model-a");
    repo.search(first.clone(), cache.clone(), PLENTY)
        .search("order", None)
        .unwrap();
    let second = FakeEmbedder::new("model-b");
    repo.search(second.clone(), cache.clone(), PLENTY)
        .search("order", None)
        .unwrap();
    assert_eq!((first.texts(), second.texts()), (4, 4));
    let again = FakeEmbedder::new("model-a");
    repo.search(again.clone(), cache, PLENTY)
        .search("order", None)
        .unwrap();
    assert_eq!(again.texts(), 0, "the first space is still there");
}

#[test]
fn cached_vectors_of_another_length_are_a_miss() {
    let repo = shop();
    let cache = memory();
    let embedder = FakeEmbedder::new("fake");
    let search = repo.search(embedder.clone(), cache.clone(), PLENTY);
    let path = "libs/colors/src/parse.ts";
    let wrong = FileVectors::new(FAKE_DIMS + 1, Vec::new(), &[]).unwrap();
    cache.put("fake.chunks3", &repo.blob_id(path), &wrong);
    search.search("parse", Some(path)).unwrap();
    assert_eq!(embedder.texts(), 1, "embedded again despite the entry");
}

#[test]
fn past_the_budget_the_answer_counts_what_is_not_indexed() {
    let repo = shop();
    let cache = memory();
    let embedder = FakeEmbedder::new("fake");
    let none = repo.search(embedder.clone(), cache.clone(), Duration::ZERO);
    none.index(Some("libs/colors"), &mut |_, _| {}).unwrap();
    let embedded = embedder.texts();
    let answer = none.search("save the order in the database", None).unwrap();
    assert_eq!(
        embedder.texts(),
        embedded,
        "nothing embedded past the budget"
    );
    let lines: Vec<&str> = answer.lines().collect();
    assert!(
        lines[0].starts_with("libs/colors/src/parse.ts:1-3"),
        "{answer}"
    );
    assert_eq!(
        lines.last().unwrap(),
        &"2 files not indexed yet: run `codeglance index`"
    );
    let within = repo.search(embedder.clone(), cache, PLENTY);
    let answer = within
        .search("save the order in the database", None)
        .unwrap();
    assert!(!answer.contains("not indexed"), "{answer}");
    assert!(answer.starts_with("libs/orders/src/orders.ts:1-3"));
}

/// One embedding takes longer than the whole budget, so the search embeds
/// exactly one file: the first in its order.
#[test]
fn out_of_budget_the_file_with_the_question_s_words_is_embedded_first() {
    let repo = TempRepo::new();
    repo.write(
        "a-old-scripts/backfill.ts",
        "export function backfillImages() {\n  return images.copy();\n}\n",
    )
    .write(
        "b-tools/colors.ts",
        "export function parseColor(hex) {\n  return parseInt(hex, 16);\n}\n",
    )
    .write(
        "src/accounts/session.ts",
        "export function renewAccessToken(account) {\n  return account.refresh();\n}\n",
    )
    .commit();
    let embedder = FakeEmbedder::slow(Duration::from_millis(300));
    let search = repo.search(embedder.clone(), memory(), Duration::from_millis(100));
    let answer = search.search("refresh the access token", None).unwrap();
    assert_eq!(embedder.calls(), 1, "{answer}");
    assert!(
        answer.starts_with("src/accounts/session.ts:1-3"),
        "the budget went to a file that sorts first: {answer}"
    );
    assert!(answer.ends_with("2 files not indexed yet: run `codeglance index`"));
}

#[test]
fn index_counts_the_words_of_every_file_too() {
    let repo = shop();
    let terms = Arc::new(MemoryTerms::default());
    let search = repo.search_with(FakeEmbedder::new("fake"), memory(), terms.clone(), PLENTY);
    search.index(None, &mut |_, _| {}).unwrap();
    let space = format!("words{WORDS_VERSION}.chunks{CHUNKER_VERSION}");
    for path in [
        "libs/orders/src/orders.ts",
        "libs/orders/src/cart.ts",
        "libs/colors/src/parse.ts",
    ] {
        assert!(terms.get(&space, &repo.blob_id(path)).is_some(), "{path}");
    }
}

#[test]
fn index_embeds_what_is_missing_and_counts_everything() {
    let repo = shop();
    let embedder = FakeEmbedder::new("fake");
    let search = repo.search(embedder.clone(), memory(), PLENTY);
    let mut seen = Vec::new();
    let report = search
        .index(None, &mut |done, total| seen.push((done, total)))
        .unwrap();
    assert_eq!((report.files, report.embedded, report.chunks), (3, 3, 4));
    assert_eq!(seen, [(1, 3), (2, 3), (3, 3)]);
    let again = search.index(Some("libs/orders"), &mut |_, _| {}).unwrap();
    assert_eq!((again.files, again.embedded, again.chunks), (2, 0, 3));
    assert_eq!(embedder.texts(), 4);
}

#[test]
fn a_failing_model_or_an_empty_question_is_an_error() {
    let repo = shop();
    let broken = repo.search(FakeEmbedder::failing(), memory(), PLENTY);
    let error = broken.search("order", None).unwrap_err();
    assert!(format!("{error:#}").contains("broken"), "{error:#}");
    assert!(broken.index(None, &mut |_, _| {}).is_err());
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    assert!(search.search("   ", None).is_err());
}

#[test]
fn a_scope_without_source_says_so() {
    let repo = TempRepo::new();
    repo.write("docs/guide.md", "# guide\n").commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    assert_eq!(
        search.search("anything", None).unwrap(),
        "no code to search here (TypeScript, JavaScript, Rust, Python, Go, Java, Vue, Svelte or Astro)"
    );
}

/// `top` over the cosine alone.
fn by_dense(query: &[f32], files: &[(String, FileVectors)], n: usize) -> Vec<Hit> {
    let scored = files
        .iter()
        .flat_map(|(path, vectors)| {
            vectors
                .scores(query)
                .map(move |(span, score)| (score, path.as_str(), span))
        })
        .collect();
    top(scored, n)
}

fn file(names: &[&str]) -> FileVectors {
    let spans = names
        .iter()
        .enumerate()
        .map(|(i, name)| Span {
            start_line: i + 1,
            end_line: i + 1,
            kind: "function".into(),
            name: (*name).into(),
        })
        .collect();
    let vectors: Vec<Vec<f32>> = names.iter().map(|name| bag_of_words(name)).collect();
    FileVectors::new(FAKE_DIMS, spans, &vectors).unwrap()
}

#[test]
fn ranking_keeps_the_best_n_and_breaks_ties_by_path_then_line() {
    let files = vec![
        ("b.ts".to_owned(), file(&["alpha", "beta", "alpha"])),
        ("a.ts".to_owned(), file(&["gamma", "alpha"])),
    ];
    let hits: Vec<(String, usize)> = by_dense(&bag_of_words("alpha"), &files, 3)
        .into_iter()
        .map(|hit: Hit| (hit.path, hit.span.start_line))
        .collect();
    assert_eq!(
        hits,
        [("a.ts".into(), 2), ("b.ts".into(), 1), ("b.ts".into(), 3)]
    );
    assert_eq!(by_dense(&bag_of_words("alpha"), &files, 0), []);
    assert_eq!(by_dense(&bag_of_words("alpha"), &files, 99).len(), 5);
}

#[test]
fn one_file_left_out_is_one_file() {
    let repo = shop();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), Duration::ZERO);
    search.index(Some("libs/orders"), &mut |_, _| {}).unwrap();
    let answer = search.search("order", None).unwrap();
    assert!(
        answer.ends_with("\n1 file not indexed yet: run `codeglance index`"),
        "{answer}"
    );
    let nothing = repo.search(FakeEmbedder::new("other"), memory(), Duration::ZERO);
    assert_eq!(
        nothing.search("order", None).unwrap(),
        "3 files not indexed yet: run `codeglance index`"
    );
}

#[test]
fn a_file_without_chunks_never_calls_the_model_and_counts_as_indexed() {
    let repo = TempRepo::new();
    repo.write("src/blank.ts", "\n\n").commit();
    let embedder = FakeEmbedder::new("fake");
    let search = repo.search(embedder.clone(), memory(), PLENTY);
    let report = search.index(None, &mut |_, _| {}).unwrap();
    assert_eq!((report.files, report.embedded, report.chunks), (1, 1, 0));
    assert_eq!(embedder.calls(), 0);
    let again = search.index(None, &mut |_, _| {}).unwrap();
    assert_eq!(again.embedded, 0, "its empty entry is cached");
}

/// Returns one vector too few.
struct Short;

impl Embedder for Short {
    fn id(&self) -> &str {
        "short"
    }
    fn dims(&self) -> usize {
        FAKE_DIMS
    }
    fn embed_code(&self, texts: &[&str]) -> anyhow::Result<Vec<Vec<f32>>> {
        Ok(texts
            .iter()
            .skip(1)
            .map(|text| bag_of_words(text))
            .collect())
    }
    fn embed_query(&self, query: &str) -> anyhow::Result<Vec<f32>> {
        Ok(bag_of_words(query))
    }
}

fn index_with(embedder: Arc<dyn Embedder>) -> Index {
    let outlines = Outlines::new(Box::new(MemoryCache::default()), Outliners::code());
    Index::new(outlines, memory(), embedder)
}

#[test]
fn vectors_that_do_not_fit_the_chunks_are_an_error() {
    let repo = shop();
    let index = index_with(Arc::new(Short));
    let error = index
        .build(&repo.scan(), "libs/orders/src/orders.ts")
        .unwrap_err();
    assert!(format!("{error:#}").contains("do not fit"), "{error:#}");
}

#[test]
fn only_a_file_git_knows_is_looked_up() {
    let repo = shop();
    let index = index_with(FakeEmbedder::new("fake"));
    assert_eq!(index.space(), "fake.chunks3");
    assert!(index.cached(&repo.scan(), "libs/none.ts").is_err());
    assert!(index.build(&repo.scan(), "../outside.ts").is_err());
}

#[test]
fn equal_scores_in_one_file_go_by_line_whatever_the_chunk_order() {
    let span = |start_line| Span {
        start_line,
        end_line: start_line,
        kind: "function".into(),
        name: "alpha".into(),
    };
    let alpha = bag_of_words("alpha");
    let vectors = FileVectors::new(
        FAKE_DIMS,
        vec![span(9), span(2)],
        &[alpha.clone(), alpha.clone()],
    );
    let files = vec![("a.ts".to_owned(), vectors.unwrap())];
    let lines: Vec<usize> = by_dense(&alpha, &files, 2)
        .iter()
        .map(|hit| hit.span.start_line)
        .collect();
    assert_eq!(lines, [2, 9]);
}

/// What the server and the CLI build: a document is outlined for map_file
/// but never embedded, so search answers with code.
#[test]
fn the_standard_search_leaves_documents_out() {
    let repo = shop();
    repo.write(
        "docs/orders.md",
        "# Save the order\n\nsave order database\n",
    )
    .commit();
    let root = codeglance::repo::Root::find(repo.root()).unwrap();
    let embedder = FakeEmbedder::new("fake");
    let search = codeglance::search::Search::standard(&root, embedder.clone());
    let answer = search
        .search("save the order in the database", None)
        .unwrap();
    assert!(
        answer.starts_with("libs/orders/src/orders.ts:1-3"),
        "{answer}"
    );
    assert!(!answer.contains(".md"), "{answer}");
    assert_eq!(embedder.texts(), 4, "the four chunks of code only");
}

#[test]
fn prompt_search_never_builds_missing_vectors_or_returns_partial_matches() {
    let repo = shop();
    let embedder = FakeEmbedder::new("fake");
    let search = repo.search(embedder.clone(), memory(), PLENTY);
    let task = "parse a hex color";
    let cold = search.ranked_existing(task).unwrap();
    assert!(cold.hits.is_empty() && cold.unindexed > 0);
    assert_eq!(embedder.calls(), 0);
    let expected = search
        .ranked(task, None, codeglance::search::WEIGHTS)
        .unwrap();
    assert_eq!(search.ranked_existing(task).unwrap(), expected);
    repo.write("libs/colors/src/parse.ts", "function changed() {}");
    let partial = search.ranked_existing(task).unwrap();
    assert!(partial.hits.is_empty() && partial.unindexed == 1);
}

#[test]
fn asking_for_tests_changes_the_preference_between_identical_chunks() {
    let repo = TempRepo::new();
    let body = "export function saveOrder(order) { return order; }\n";
    repo.write("src/orders.ts", body)
        .write("tests/orders.ts", body)
        .write("fixtures/orders.ts", body)
        .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    for (query, expected) in [
        ("saveOrder", "src/orders.ts"),
        ("tests for saveOrder", "tests/orders.ts"),
        ("где тесты для saveOrder", "tests/orders.ts"),
        ("знайди тести для saveOrder", "tests/orders.ts"),
        ("saveOrder without tests", "src/orders.ts"),
    ] {
        let ranked = search
            .ranked(query, None, codeglance::search::WEIGHTS)
            .unwrap();
        assert_eq!(ranked.hits[0].path, expected, "{query}");
        assert_eq!(search.ranked_existing(query).unwrap(), ranked);
    }
}

#[test]
fn a_named_definition_beats_a_caller_repeating_its_name() {
    use codeglance::search::{COSINE_ALONE, WEIGHTS};
    let repo = TempRepo::new();
    repo.write(
        "a.ts",
        "export function retry() {\n  saveOrder();\n  saveOrder();\n}\n",
    )
    .write(
        "b.ts",
        "export function saveOrder() { return database.insert(); }\n",
    )
    .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let cosine = search.ranked("saveOrder", None, COSINE_ALONE).unwrap();
    assert_eq!(cosine.hits[0].span.name, "retry");
    for query in ["saveOrder", "save order", "save_order", "`saveOrder()`"] {
        let result = search.ranked(query, None, WEIGHTS).unwrap();
        assert_eq!(result.hits[0].span.name, "saveOrder", "{query}: {result:?}");
        assert_eq!(search.ranked_existing(query).unwrap(), result);
    }
}

#[test]
fn a_description_distinguishes_rust_inline_tests_from_their_implementation() {
    use codeglance::search::{COSINE_ALONE, WEIGHTS};
    let repo = TempRepo::new();
    repo.write(
        "src/lib.rs",
        "fn save_order() {}\nmod tests {\n    fn save_order() {}\n}\n",
    )
    .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    for (q, gap) in [
        ("save order", -1.0),
        ("how do we save an order", -2.0),
        ("find the tests for saving an order", 2.0),
    ] {
        let delta = |weights| {
            let result = search.ranked(q, None, weights).unwrap();
            let score = |name| {
                result
                    .hits
                    .iter()
                    .find(|h| h.span.name == name)
                    .unwrap()
                    .score
            };
            score("tests.save_order") - score("save_order")
        };
        // Isolate the structural signal from the extra module name in BM25.
        let structural = codeglance::search::Weights {
            demotion: WEIGHTS.demotion,
            ..COSINE_ALONE
        };
        assert!(
            (delta(structural) - delta(COSINE_ALONE) - gap).abs() < 0.001,
            "{q}"
        );
    }
}

#[test]
fn descriptions_reduce_word_overlap_and_short_chunk_penalties() {
    use codeglance::search::{COSINE_ALONE, WEIGHTS};
    let repo = TempRepo::new();
    repo.write("orders.ts", "export function saveOrder() {}\n")
        .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    for (q, expected) in [
        ("how to save an order", 1.5 - 1.0),
        ("how do we save an order", 1.5 * 0.25 - 0.5),
    ] {
        let score = |weights| search.ranked(q, None, weights).unwrap().hits[0].score;
        assert!(
            (score(WEIGHTS) - score(COSINE_ALONE) - expected).abs() < 0.001,
            "{q}"
        );
    }
}

#[test]
fn disk_index_embeds_only_changed_inputs_and_rebuilds_spans() {
    use codeglance::vectors::DiskVectors;
    let repo = TempRepo::new();
    let embedder = FakeEmbedder::new("reuse");
    let reopen = || {
        repo.search(
            embedder.clone(),
            Arc::new(DiskVectors::new(&repo.cache())),
            PLENTY,
        )
    };
    let red = "fn red() { paint_crimson(); }";
    let blue = "fn blue() { paint_azure(); }";
    let green = "fn green() { paint_lime(); }";
    repo.write("paint.rs", &format!("{red}\n{blue}\n{green}\n"))
        .commit();
    reopen().index(None, &mut |_, _| {}).unwrap();
    assert_eq!(embedder.texts(), 3);
    repo.write(
        "paint.rs",
        &format!("{blue}\nfn green() {{ paint_olive(); }}\n{red}\n"),
    );
    let check = |query| {
        let actual = reopen().search(query, None).unwrap();
        let cold = repo.search(FakeEmbedder::new("reuse"), memory(), PLENTY);
        assert_eq!(actual, cold.search(query, None).unwrap());
    };
    check("paint olive");
    assert_eq!(embedder.texts(), 4);
    repo.write(
        "paint.rs",
        &format!("\n{red}\n{blue}\nfn green() {{ paint_olive(); }}\n"),
    );
    let moved = reopen().index(None, &mut |_, _| {}).unwrap();
    assert_eq!((moved.embedded, moved.reused_chunks), (0, 3));
    check("paint crimson");
    assert_eq!(embedder.calls(), 2, "moving code needs no model call");
    let other = FakeEmbedder::new("different");
    repo.search(
        other.clone(),
        Arc::new(DiskVectors::new(&repo.cache())),
        PLENTY,
    )
    .index(None, &mut |_, _| {})
    .unwrap();
    assert_eq!(other.texts(), 3);
}

#[test]
fn a_corrupt_reuse_hint_is_a_cache_miss() {
    use codeglance::vectors::{DiskVectors, VECTORS_FOLDER};
    use std::fs;
    let repo = TempRepo::new();
    let embedder = FakeEmbedder::new("reuse");
    let search = repo.search(
        embedder.clone(),
        Arc::new(DiskVectors::new(&repo.cache())),
        PLENTY,
    );
    repo.write("a.rs", "fn a() {}\nfn b() {}\n").commit();
    search.index(None, &mut |_, _| {}).unwrap();
    let path = fs::read_dir(repo.cache_folder(VECTORS_FOLDER))
        .unwrap()
        .flat_map(|entry| fs::read_dir(entry.unwrap().path()).unwrap())
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|s| s == "rows"))
        .unwrap();
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(path, bytes).unwrap();
    repo.write("a.rs", "fn a() {}\nfn c() {}\n");
    search.index(None, &mut |_, _| {}).unwrap();
    assert_eq!(embedder.texts(), 4);
}

#[test]
fn a_descriptive_query_can_favor_a_declaration_over_its_consumer() {
    use codeglance::search::{COSINE_ALONE, Weights};
    let repo = TempRepo::new();
    repo.write(
        "pool.rs",
        "const CAP: u32 = 32;\nfn available() -> u32 { CAP }\n",
    )
    .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let query = "maximum number of clients per worker";
    let gap = |weights| {
        let result = search.ranked(query, None, weights).unwrap();
        let score = |kind| {
            result
                .hits
                .iter()
                .find(|hit| hit.span.kind == kind)
                .unwrap()
                .score
        };
        score("const") - score("function")
    };
    let structural = Weights {
        demotion: 1.0,
        ..COSINE_ALONE
    };
    assert!((gap(structural) - gap(COSINE_ALONE) - 0.6).abs() < 0.001);
}

#[test]
fn one_search_brings_source_dependencies_callers_and_tests() {
    let repo = TempRepo::new();
    repo.write("src/money.ts", "export type Price = number;\nexport function cents(p: Price) { return p * 100; }\n")
        .write("src/cart.ts", "import { Price, cents } from './money';\nfunction hidden() {}\nexport function totalCost(p: Price) {\n  // hidden()\n  const note = 'hidden()';\n  return cents(p);\n}\n")
        .write("src/order.ts", "import { totalCost } from './cart';\nexport function submit() { return totalCost(42); }\n")
        .write("src/order.test.ts", "import { submit } from './order';\nsubmit();\n")
        .write("src/cart.test.ts", "import { totalCost } from './cart';\ntotalCost(1);\n")
        .write("src/unrelated.ts", "function stranger() { totalCost(); }\n")
        .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let answer = search
        .with_context("totalCost", Some("src/cart.ts"))
        .unwrap();
    for expected in [
        "Implementation",
        "return cents(p);",
        "Depends on  src/money.ts:1 Price",
        "Depends on  src/money.ts:2 cents",
        "Used by  src/order.ts:2 submit",
        "Test  src/cart.test.ts:2",
        "Test via submit  src/order.test.ts:2",
    ] {
        assert!(answer.contains(expected), "{expected} missing in {answer}");
    }
    assert!(
        !answer.contains("Depends on  src/cart.ts:2 hidden"),
        "{answer}"
    );
    assert!(!answer.contains("unrelated.ts"), "{answer}");
    assert!(
        !search
            .search("totalCost", None)
            .unwrap()
            .contains("Implementation")
    );
}

#[test]
fn context_uses_current_lines_and_caps_long_implementations() {
    let repo = TempRepo::new();
    repo.write("main.rs", "fn execute() { old(); }\n").commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    assert!(
        search
            .with_context("execute", None)
            .unwrap()
            .contains("old();")
    );
    repo.write(
        "main.rs",
        &format!(
            "fn execute() {{\n{}  last();\n}}\n",
            "  step();\n".repeat(50)
        ),
    );
    let answer = search.with_context("execute", None).unwrap();
    assert!(
        answer.contains("step();") && answer.contains('…'),
        "{answer}"
    );
    assert!(!answer.contains("last();") && !answer.contains("old();"));
}

#[test]
fn context_does_not_treat_local_shadowing_as_an_imported_call() {
    let repo = TempRepo::new();
    repo.write("helpers.ts","export function calculate() { return 1; }\n")
        .write("order.ts","import { calculate } from './helpers';\nexport function checkout() {\n  const calculate = () => 2;\n  return calculate();\n}\n")
        .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let answer = search.with_context("checkout", Some("order.ts")).unwrap();
    assert!(answer.contains("return calculate();"), "{answer}");
    assert!(!answer.contains("Depends on  helpers.ts"), "{answer}");
}

#[test]
fn an_unchanged_context_receipt_still_refreshes_tests_and_detects_edits_beyond_the_excerpt() {
    let repo = TempRepo::new();
    let source = |tail| {
        format!(
            "export function deliver() {{\n{}  return {tail};\n}}\n",
            "  retry();\n".repeat(45)
        )
    };
    repo.write("send.ts", &source(1)).commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let first = search.with_context("deliver", Some("send.ts")).unwrap();
    let seen = vec![
        first
            .lines()
            .find_map(|s| s.strip_prefix("Implementation  "))
            .unwrap()
            .to_owned(),
    ];
    repo.write(
        "send.test.ts",
        "import { deliver } from './send';\ndeliver();\n",
    )
    .commit();
    let ask = || {
        search
            .context_at("deliver", Some("send.ts"), 5, &seen)
            .unwrap()
    };
    let again = ask();
    assert!(
        again.contains("Unchanged")
            && !again.contains("retry();")
            && again.contains("Test  send.test.ts:2"),
        "{again}"
    );
    let full = repo
        .tools()
        .0
        .read_reusing("deliver", None, Some(&seen))
        .unwrap();
    assert!(
        full.text.contains("return 1;"),
        "a shorter excerpt must not suppress a longer read"
    );
    repo.write("send.ts", &source(2));
    let edited = ask();
    assert!(
        edited.contains("retry();") && !edited.contains("Unchanged"),
        "{edited}"
    );
}

#[test]
fn context_follows_two_imports_and_stops_at_the_requested_depth() {
    let repo = TempRepo::new();
    repo.write("a.ts","import { prepare } from './b';\nexport function submit() { return prepare(); }\n")
        .write("b.ts","import { write } from './c';\nimport { submit } from './a';\nexport function prepare() { return write() || submit(); }\n")
        .write("c.ts","export function write() { return true; }\n").commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let ask = |depth| {
        search
            .context_at("submit", Some("a.ts"), depth, &[])
            .unwrap()
    };
    let answer = ask(2);
    assert!(answer.contains("Via prepare  c.ts:1 write"), "{answer}");
    assert!(!answer.contains("Via prepare  a.ts"), "{answer}");
    assert!(!ask(1).contains("Via prepare"));
}

#[test]
fn query_specific_excerpts_keep_the_signature_and_have_separate_receipts() {
    let repo = TempRepo::new();
    repo.write(
        "src/main.rs",
        &format!(
            "fn submit() {{\n{}  retry_payment();\n{}  cancel_order();\n}}\n",
            "  wait();\n".repeat(48),
            "  wait();\n".repeat(42)
        ),
    )
    .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let ask = |q, seen: &[String]| search.context_at(q, None, 2, seen).unwrap();
    let first = ask("submit retry payment", &[]);
    assert!(
        first.contains("1 | fn submit")
            && first.contains("50 |   retry_payment();")
            && !first.contains("cancel_order();"),
        "{first}"
    );
    let id = first
        .lines()
        .find_map(|l| l.strip_prefix("Implementation  "))
        .unwrap()
        .to_owned();
    let second = ask("submit cancel order", &[id]);
    assert!(
        second.contains("cancel_order();") && !second.contains("Unchanged"),
        "{second}"
    );
    assert!(second.lines().filter(|line| line.contains(" | ")).count() <= 40);
}

#[test]
fn context_connects_a_consumed_interface_with_its_implementation_and_nearest_project() {
    let repo = TempRepo::new();
    repo.write("app/src/cart.ts","import { Store } from './store';\nexport function checkout(db: Store) { return db.save(); }\n")
        .write("app/src/store.ts","export interface Store { save(): boolean; }\n")
        .write("app/src/local.ts","import { Store } from './store';\nexport class Local implements Store {save(){return true;}}\n")
        .write("app/src/cart.spec.ts","export const smoke = true;\n")
        .write("app/package.json",r#"{"name":"private-config-value"}"#)
        .write("package.json","{}")
        .write("app/src/.env","PRIVATE_DATA=true")
        .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let answer = search
        .with_context("checkout", Some("app/src/cart.ts"))
        .unwrap();
    for s in [
        "Store Implemented by  app/src/local.ts:2",
        "Nearby config  app/package.json",
        "Possible test by filename  app/src/cart.spec.ts",
    ] {
        assert!(answer.contains(s), "{s} in {answer}");
    }
    for s in [
        "Nearby config  package.json",
        "private-config-value",
        ".env",
        "PRIVATE_DATA",
    ] {
        assert!(!answer.contains(s), "{answer}");
    }
}

#[test]
fn a_task_includes_numbered_source_for_confirmed_helpers_types_and_tests() {
    let repo = TempRepo::new();
    repo.write("price.ts","export type Price = number;\nexport function scale(p: Price){ return p * 100; }\n")
        .write("cart.ts","import { Price, scale } from './price';\nexport function total(p:Price){ return scale(p); }\n")
        .write("cart.test.ts","import {total} from './cart';\nexpect(total(12)).toBe(1200);\n")
        .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let answer = search.task("total", Some("cart.ts"), 2, &[]).unwrap();
    for s in [
        "Type excerpt  price.ts:1",
        "Helper excerpt  price.ts:2",
        "return p * 100",
        "Test excerpt  cart.test.ts",
        "toBe(1200)",
    ] {
        assert!(answer.contains(s), "missing {s} in {answer}");
    }
    assert!(
        !search
            .with_context("total", Some("cart.ts"))
            .unwrap()
            .contains("return p * 100")
    );
}

#[test]
fn context_depends_on_a_method_called_on_a_value_whose_type_the_body_never_names() {
    let repo = TempRepo::new();
    repo.write("cart.ts", "export class Cart {\n  total() { return 1; }\n}\nexport function make() { return new Cart(); }\n")
        .write("pay.ts", "import { Cart, make } from './cart';\nexport const kept: Cart[] = [];\nexport function checkout() {\n  const held = make();\n  return held.total();\n}\n")
        .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let answer = search.with_context("checkout", Some("pay.ts")).unwrap();
    assert!(
        answer.contains("Depends on  cart.ts:2 Cart.total"),
        "{answer}"
    );
}

#[test]
fn context_depends_on_a_rust_method_in_an_impl_away_from_its_type() {
    let repo = TempRepo::new();
    repo.write("src/lib.rs", "pub mod cart;\npub mod till;\n")
        .write("src/cart/mod.rs", "mod sum;\npub struct Cart;\nimpl Cart {}\n")
        .write("src/cart/sum.rs", "use super::Cart;\nimpl Cart {\n    pub fn total(&self) -> u32 {\n        1\n    }\n}\n")
        .write("src/till.rs", "use crate::cart::Cart;\npub fn checkout(cart: &Cart) -> u32 {\n    cart.total()\n}\n")
        .commit();
    let search = repo.search(FakeEmbedder::new("fake"), memory(), PLENTY);
    let answer = search
        .with_context("checkout", Some("src/till.rs"))
        .unwrap();
    assert!(
        answer.contains("Depends on  src/cart/mod.rs:2 Cart\n"),
        "{answer}"
    );
    assert!(
        answer.contains("Depends on  src/cart/sum.rs:3 Cart.total"),
        "{answer}"
    );
}
