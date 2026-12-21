mod support;

use codeglance::cache_dir::CacheDir;
use codeglance::chunk::Span;
use codeglance::eval::question::{self, Question, Split, Splits};
use codeglance::eval::report::{self, Outcome, Scope};
use codeglance::eval::score::{Tally, rank};
use codeglance::eval::{self, Set, corpora};
use codeglance::repo::Root;
use codeglance::search::{Hit, Search};
use serde_json::json;
use std::fs;
use std::path::Path;
use support::{FakeEmbedder, git_in};

fn hit(path: &str, start: usize, end: usize, name: &str) -> Hit {
    Hit {
        path: path.to_owned(),
        span: Span {
            start_line: start,
            end_line: end,
            kind: "function".to_owned(),
            name: name.to_owned(),
        },
        score: 0.0,
    }
}

fn question(line: &str) -> Question {
    question::parse(line).unwrap().remove(0)
}

fn asked(file: &str, symbol: &str, at: usize) -> Question {
    question(
        &json!({"corpus": "c", "lang": "rust", "q": "do it", "file": file, "symbol": symbol,
                "line": at, "also": [], "split": "tune", "kind": "function", "difficulty": "easy"})
        .to_string(),
    )
}

#[test]
fn the_place_is_that_of_the_first_hit_covering_the_answer_s_line() {
    let q = asked("src/a.rs", "parse", 12);
    let hits = [
        hit("src/b.rs", 10, 20, "parse"),
        hit("src/a.rs", 1, 9, "other"),
        hit("src/a.rs", 10, 20, "parse"),
        hit("src/a.rs", 10, 20, "parse"),
    ];
    assert_eq!(rank(&hits, &q), Some(3));
    assert_eq!(
        rank(&[hit("src/a.rs", 12, 12, "x")], &q),
        Some(1),
        "both ends count"
    );
    assert_eq!(rank(&[hit("src/a.rs", 13, 30, "parse")], &q), None);
    assert_eq!(rank(&[hit("src/a.rs", 1, 11, "parse")], &q), None);
}

#[test]
fn a_hit_in_another_file_is_not_an_answer_whatever_its_name() {
    let q = asked("src/a.rs", "parse", 12);
    assert_eq!(rank(&[hit("src/other/a.rs", 10, 20, "parse")], &q), None);
    assert_eq!(rank(&[hit("src/a.rs.bak", 10, 20, "parse")], &q), None);
}

#[test]
fn a_method_is_found_by_its_lines_however_the_hit_names_it() {
    let q = asked("src/cart.ts", "Cart.add", 40);
    let hits = [
        hit("src/cart.ts", 1, 30, "Cart"),
        hit("src/cart.ts", 38, 45, "add"),
    ];
    assert_eq!(rank(&hits, &q), Some(2));
}

#[test]
fn any_also_answer_counts_and_the_first_one_found_wins() {
    let q = question(
        &json!({"corpus": "c", "lang": "rust", "q": "x", "file": "a.rs", "symbol": "a",
                "line": 5, "also": [{"file": "b.rs", "symbol": "b", "line": 7}], "split": "held"})
        .to_string(),
    );
    assert_eq!(
        rank(&[hit("z.rs", 1, 9, "z"), hit("b.rs", 6, 8, "b")], &q),
        Some(2)
    );
    assert_eq!(
        rank(&[hit("b.rs", 6, 8, "b"), hit("a.rs", 1, 9, "a")], &q),
        Some(1)
    );
    assert_eq!(
        rank(&[hit("b.rs", 1, 5, "b")], &q),
        None,
        "the also's own line"
    );
}

#[test]
fn an_answer_past_the_tenth_hit_is_not_in_the_ten() {
    let q = asked("a.rs", "a", 5);
    let mut hits: Vec<Hit> = (0..10)
        .map(|i| hit(&format!("z{i}.rs"), 1, 9, "z"))
        .collect();
    hits.push(hit("a.rs", 1, 9, "a"));
    assert_eq!(rank(&hits, &q), None);
    hits.swap(9, 10);
    assert_eq!(rank(&hits, &q), Some(10));
}

#[test]
fn first_in_ten_and_mrr_are_shares_of_every_question() {
    let mut tally = Tally::default();
    for place in [Some(1), Some(2), None, Some(4)] {
        tally.add(place);
    }
    let metrics = tally.metrics();
    assert_eq!(tally.questions(), 4);
    assert_eq!(metrics.first, 0.25);
    assert_eq!(metrics.in_ten, 0.75);
    assert_eq!(metrics.mrr, (1.0 + 0.5 + 0.25) / 4.0);
    let none = Tally::default().metrics();
    assert_eq!((none.first, none.in_ten, none.mrr), (0.0, 0.0, 0.0));
}

fn outcome(corpus: &str, lang: &str, split: Split, whole: Option<usize>) -> Outcome {
    Outcome {
        corpus: corpus.to_owned(),
        lang: lang.to_owned(),
        split,
        q: "q".to_owned(),
        whole,
        cosine: None,
    }
}

#[test]
fn rows_group_by_corpus_language_and_all_each_split_and_both() {
    let outcomes = [
        outcome("rg", "rust", Split::Tune, Some(1)),
        outcome("cg", "rust", Split::Held, Some(2)),
        outcome("zod", "typescript", Split::Held, None),
    ];
    let rows = report::rows(&outcomes);
    let find = |scope, name: &str, split| {
        rows.iter()
            .find(|r| r.scope == scope && r.name == name && r.split == split)
            .unwrap_or_else(|| panic!("{scope:?} {name} {split:?}: {rows:?}"))
    };
    let rust = find(Scope::Language, "rust", Splits::All);
    assert_eq!(
        (rust.questions, rust.whole.first, rust.whole.mrr),
        (2, 0.5, 0.75)
    );
    assert_eq!(find(Scope::Language, "rust", Splits::Held).questions, 1);
    assert_eq!(find(Scope::Corpus, "zod", Splits::Held).whole.in_ten, 0.0);
    let all = find(Scope::All, "all", Splits::All);
    assert_eq!((all.questions, all.cosine.in_ten), (3, 0.0));
    assert_eq!(find(Scope::All, "all", Splits::Tune).questions, 1);
    assert!(
        !rows
            .iter()
            .any(|r| r.scope == Scope::Corpus && r.name == "zod" && r.split == Splits::Tune),
        "no row for a split a group has no question in"
    );
    let one_split = report::rows(&outcomes[1..]);
    assert!(
        one_split.iter().all(|r| r.split == Splits::Held),
        "{one_split:?}"
    );
}

#[test]
fn the_json_holds_every_row_and_every_question_s_places() {
    let outcomes = [outcome("rg", "rust", Split::Tune, Some(3))];
    let rows = report::rows(&outcomes);
    let value = report::json(&rows, &outcomes);
    let row = &value["rows"][0];
    assert_eq!(row["scope"], "corpus");
    assert_eq!(row["name"], "rg");
    assert_eq!(row["split"], "tune");
    assert_eq!(row["questions"], 1);
    let whole = row["whole"].as_object().unwrap();
    assert_eq!(whole.keys().collect::<Vec<_>>(), ["first", "in_ten", "mrr"]);
    assert!((row["whole"]["mrr"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-9);
    assert_eq!(row["cosine"]["in_ten"], 0.0);
    assert_eq!(value["rows"].as_array().unwrap().len(), 3);
    assert_eq!(
        value["questions"][0],
        json!({"corpus": "rg", "lang": "rust", "split": "tune", "q": "q", "whole": 3, "cosine": null})
    );
    let table = report::table(&rows);
    assert!(
        table.contains("| rg | tune | 1 | 0% | 100% | 0.33 | 0% | 0% | 0.00 |"),
        "{table}"
    );
}

const MANIFEST: &str = r#"
[[corpus]]
name = "shop"
lang = "typescript"
url = "https://example.com/shop"
commit = "COMMIT"
"#;

fn manifest(commit: &str) -> Vec<corpora::Corpus> {
    corpora::parse(&MANIFEST.replace("COMMIT", commit)).unwrap()
}

fn questions(lines: &[(&str, &str, usize, &str)]) -> Vec<Question> {
    lines
        .iter()
        .map(|(q, file, line, split)| {
            question(
                &json!({"corpus": "shop", "lang": "typescript", "q": q, "file": file,
                        "symbol": "s", "line": line, "split": split})
                .to_string(),
            )
        })
        .collect()
}

#[test]
fn only_keeps_the_questions_of_the_split_asked() {
    let set = Set::new(
        manifest(&"a".repeat(40)),
        questions(&[("one", "a.ts", 1, "tune"), ("two", "a.ts", 1, "held")]),
    )
    .unwrap();
    let qs = |splits| -> Vec<String> {
        set.clone()
            .only(splits)
            .questions
            .into_iter()
            .map(|q| q.q)
            .collect()
    };
    assert_eq!(qs(Splits::Tune), ["one"]);
    assert_eq!(qs(Splits::Held), ["two"]);
    assert_eq!(qs(Splits::All), ["one", "two"]);
}

#[test]
fn the_repository_s_sets_load_from_the_file_asked_for() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("eval");
    let blind = Set::load(&dir, Path::new(eval::QUESTIONS_FILE)).unwrap();
    assert_eq!(blind.questions.len(), 120);
    let named = Set::load(&dir, Path::new(eval::IDENTIFIER_QUESTIONS_FILE)).unwrap();
    assert_eq!(named.questions.len(), 30);
    assert!(named.questions.iter().all(|q| q.split == Split::Held));
    let error = Set::load(&dir, Path::new("absent.jsonl")).unwrap_err();
    assert!(format!("{error:#}").contains("absent.jsonl"), "{error:#}");
}

#[test]
fn a_question_about_a_corpus_or_language_the_set_lacks_is_refused() {
    let mut stray = questions(&[("one", "a.ts", 1, "tune")]);
    stray[0].corpus = "elsewhere".to_owned();
    assert!(Set::new(manifest(&"a".repeat(40)), stray).is_err());
    let mut other = questions(&[("one", "a.ts", 1, "tune")]);
    other[0].lang = "rust".to_owned();
    let error = Set::new(manifest(&"a".repeat(40)), other).unwrap_err();
    assert!(error.to_string().contains("not rust"), "{error}");
}

#[test]
fn a_corpus_name_that_is_a_path_or_a_short_commit_is_refused() {
    for name in ["../up", "a/b", ".hidden", "", "x y"] {
        let text = MANIFEST
            .replace("shop", name)
            .replace("COMMIT", &"a".repeat(40));
        assert!(corpora::parse(&text).is_err(), "{name:?}");
    }
    assert!(corpora::parse(&MANIFEST.replace("COMMIT", "abc123")).is_err());
    assert!(corpora::parse(&MANIFEST.replace("COMMIT", &"g".repeat(40))).is_err());
}

/// A corpora folder holding `shop`, one TypeScript repository, committed.
fn corpora_with_shop() -> (tempfile::TempDir, String) {
    let corpora = tempfile::tempdir().unwrap();
    let shop = corpora.path().join("shop");
    fs::create_dir_all(shop.join("src")).unwrap();
    git_in(&shop, &["init", "-q", "-b", "main"]);
    fs::write(
        shop.join("src/orders.ts"),
        "export function saveOrder(order) {\n  return database.insert(order);\n}\n\n\
         export function parseColor(hex) {\n  return { red: parseInt(hex, 16) };\n}\n",
    )
    .unwrap();
    // The same code in a spec that sorts first: tied in meaning, it comes
    // first under the cosine alone and after the code under the formula,
    // which demotes tests.
    fs::write(
        shop.join("a.spec.ts"),
        "export function saveOrder(order) {\n  return database.insert(order);\n}\n",
    )
    .unwrap();
    git_in(&shop, &["add", "-A"]);
    git_in(&shop, &["commit", "-q", "--no-verify", "-m", "fixture"]);
    let head = git_in(&shop, &["rev-parse", "HEAD"]).trim().to_owned();
    (corpora, head)
}

#[test]
fn a_corpus_off_its_pinned_commit_changed_or_missing_is_refused() {
    let (corpora, head) = corpora_with_shop();
    let pinned = &manifest(&head)[0];
    assert_eq!(
        corpora::checkout(corpora.path(), pinned).unwrap(),
        corpora.path().join("shop")
    );
    let elsewhere = &manifest(&"0".repeat(40))[0];
    let error = corpora::checkout(corpora.path(), elsewhere).unwrap_err();
    assert!(error.to_string().contains("pinned to"), "{error}");
    let shop = corpora.path().join("shop");
    fs::write(shop.join("new.ts"), "export const x = 1;\n").unwrap();
    let error = corpora::checkout(corpora.path(), pinned).unwrap_err();
    assert!(error.to_string().contains("untracked"), "{error}");
    fs::remove_file(shop.join("new.ts")).unwrap();
    fs::write(shop.join("src/orders.ts"), "edited\n").unwrap();
    assert!(corpora::checkout(corpora.path(), pinned).is_err());
    git_in(&shop, &["checkout", "--", "."]);
    assert!(corpora::checkout(corpora.path(), pinned).is_ok());
    let error = corpora::checkout(Path::new("/nonexistent-corpora"), pinned).unwrap_err();
    assert!(error.to_string().contains("git clone"), "{error}");
}

#[test]
fn a_corpus_folder_inside_another_repository_is_refused() {
    let (corpora, head) = corpora_with_shop();
    let mut corpus = manifest(&head).remove(0);
    corpus.name = "src".to_owned();
    let error = corpora::checkout(&corpora.path().join("shop"), &corpus).unwrap_err();
    assert!(error.to_string().contains("of its own"), "{error}");
}

#[test]
fn run_asks_every_question_of_both_arms_through_the_search() {
    let (corpora, head) = corpora_with_shop();
    let cache = tempfile::tempdir().unwrap();
    let set = Set::new(
        manifest(&head),
        questions(&[
            ("save the order in the database", "src/orders.ts", 2, "tune"),
            ("parse a hex color", "src/orders.ts", 6, "held"),
            ("nothing answers this", "src/missing.ts", 1, "held"),
        ]),
    )
    .unwrap();
    let embedder = FakeEmbedder::new("fake");
    let open = |root: &Root| {
        let kept = CacheDir::under(cache.path(), root.dir());
        Ok(Search::kept_in(root, embedder.clone(), &kept, &kept))
    };
    let mut said = Vec::new();
    let outcomes = eval::run(&set, corpora.path(), &open, &mut |line| said.push(line)).unwrap();
    let places: Vec<_> = outcomes.iter().map(|o| (o.whole, o.cosine)).collect();
    assert_eq!(
        places,
        [(Some(1), Some(2)), (Some(1), Some(1)), (None, None)]
    );
    assert_eq!(embedder.queries(), 6, "each question once per arm");
    assert!(said[0].starts_with("shop: 2 files, 3 chunks"), "{said:?}");
    let stale = Set::new(manifest(&"0".repeat(40)), set.questions.clone()).unwrap();
    assert!(eval::run(&stale, corpora.path(), &open, &mut |_| {}).is_err());
}

#[test]
fn each_corpus_answers_only_its_own_questions_and_one_nobody_asks_about_is_not_needed() {
    let (corpora, head) = corpora_with_shop();
    let depot = corpora.path().join("depot");
    fs::create_dir_all(&depot).unwrap();
    git_in(&depot, &["init", "-q", "-b", "main"]);
    fs::write(
        depot.join("stock.ts"),
        "export function countStock() {\n  return 1;\n}\n",
    )
    .unwrap();
    git_in(&depot, &["add", "-A"]);
    git_in(&depot, &["commit", "-q", "--no-verify", "-m", "fixture"]);
    let depot_head = git_in(&depot, &["rev-parse", "HEAD"]).trim().to_owned();
    let text = format!(
        "{}{}{}",
        MANIFEST.replace("COMMIT", &head),
        MANIFEST
            .replace("shop", "depot")
            .replace("COMMIT", &depot_head),
        MANIFEST
            .replace("shop", "absent")
            .replace("COMMIT", &"0".repeat(40)),
    );
    let mut asked = questions(&[
        ("save the order", "src/orders.ts", 2, "tune"),
        ("count the stock", "stock.ts", 2, "tune"),
    ]);
    asked[1].corpus = "depot".to_owned();
    let set = Set::new(corpora::parse(&text).unwrap(), asked).unwrap();
    let cache = tempfile::tempdir().unwrap();
    let embedder = FakeEmbedder::new("fake");
    let open = |root: &Root| {
        let kept = CacheDir::under(cache.path(), root.dir());
        Ok(Search::kept_in(root, embedder.clone(), &kept, &kept))
    };
    let outcomes = eval::run(&set, corpora.path(), &open, &mut |_| {}).unwrap();
    let found: Vec<_> = outcomes
        .iter()
        .map(|o| (o.corpus.as_str(), o.whole))
        .collect();
    assert_eq!(found, [("shop", Some(1)), ("depot", Some(1))]);
}

#[test]
fn audit_reports_the_same_baseline_and_checks_labels_after_ranking() {
    let (corpora, head) = corpora_with_shop();
    let cache = tempfile::tempdir().unwrap();
    let set = Set::new(
        manifest(&head),
        questions(&[
            ("save the order in the database", "src/orders.ts", 2, "tune"),
            ("save the order in the database", "missing.ts", 1, "tune"),
        ]),
    )
    .unwrap();
    let embedder = FakeEmbedder::new("audit");
    let open = |root: &Root| {
        let kept = CacheDir::under(cache.path(), root.dir());
        Ok(Search::kept_in(root, embedder.clone(), &kept, &kept))
    };
    let run = |k| eval::audit::run(&set, corpora.path(), &open, &mut |_| {}, k);
    assert!(run(9).is_err());
    assert!(run(21).is_err());
    for k in [10, 20] {
        let rows = run(k).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["rank20"], 1);
        assert_eq!(rows[0]["before"], 1);
        assert_eq!(rows[0]["candidates"].as_array().unwrap().len(), 3);
        assert_eq!(rows[0]["candidates"][0]["covers"], true);
        assert!(rows[1]["rank20"].is_null());
        assert!(rows[1]["after"].is_null());
        for key in ["baseline_text", "reranked_text"] {
            assert_eq!(rows[0][key], rows[1][key]);
            assert!(!rows[0][key].as_str().unwrap().contains("database.insert"));
        }
    }
}

#[test]
fn semantic_audit_embeds_only_the_candidate_headers_after_search() {
    let (corpora, head) = corpora_with_shop();
    let cache = tempfile::tempdir().unwrap();
    let set = Set::new(
        manifest(&head),
        questions(&[("save the order in the database", "src/orders.ts", 2, "tune")]),
    )
    .unwrap();
    let embedder = FakeEmbedder::new("search");
    let header_model = FakeEmbedder::new("headers");
    let open = |root: &Root| {
        let kept = CacheDir::under(cache.path(), root.dir());
        Ok(Search::kept_in(root, embedder.clone(), &kept, &kept))
    };
    let rows = eval::audit::compare(
        &set,
        corpora.path(),
        &open,
        &mut |_| {},
        10,
        Some(header_model.as_ref()),
    )
    .unwrap();
    assert_eq!(rows[0]["semantic"], true);
    assert_eq!(rows[0]["before"], 1);
    assert_eq!(header_model.queries(), 1);
    assert_eq!(header_model.texts(), 3);
    assert_eq!(embedder.queries(), 1);
}
