mod support;

use codeglance::chunk::{Chunk, Span};
use codeglance::lexical::{FileTerms, query_terms};
use codeglance::search::{
    COSINE_ALONE, Indexed, SHORT_CHUNK_LINES, SHORT_DEMOTION, Signals, TEST_DEMOTION, WEIGHTS,
    Weights, demotion, fuse, hits, is_test,
};
use codeglance::vectors::{FileVectors, MemoryVectors};
use std::sync::Arc;
use std::time::Duration;
use support::{FAKE_DIMS, FakeEmbedder, TempRepo, bag_of_words};

const EVEN: Weights = Weights {
    chunk_words: 1.0,
    file_words: 1.0,
    demotion: 1.0,
};

fn order(scores: &[f32]) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..scores.len()).collect();
    indices.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    indices
}

#[test]
fn a_chunk_close_in_meaning_and_in_words_ranks_first() {
    let fused = fuse(
        &Signals {
            dense: &[0.5, 0.3, 0.1],
            chunk_words: &[2.0, 4.0, 0.0],
            file_words: &[1.0, 1.0, 0.0],
            demotion: &[0.0; 3],
        },
        EVEN,
    );
    assert_eq!(order(&fused), [0, 1, 2], "{fused:?}");
    let words_win = fuse(
        &Signals {
            dense: &[0.31, 0.3, 0.1],
            chunk_words: &[0.0, 4.0, 0.0],
            file_words: &[0.0, 1.0, 0.0],
            demotion: &[0.0; 3],
        },
        EVEN,
    );
    assert_eq!(order(&words_win), [1, 0, 2], "{words_win:?}");
}

#[test]
fn the_words_of_its_file_lift_a_chunk() {
    let fused = fuse(
        &Signals {
            dense: &[0.5, 0.49, 0.1],
            chunk_words: &[0.0; 3],
            file_words: &[0.0, 2.0, 0.0],
            demotion: &[0.0; 3],
        },
        EVEN,
    );
    assert_eq!(order(&fused), [1, 0, 2], "{fused:?}");
}

#[test]
fn without_any_word_in_common_the_meaning_alone_ranks() {
    let fused = fuse(
        &Signals {
            dense: &[0.2, 0.9, 0.5],
            chunk_words: &[0.0; 3],
            file_words: &[0.0; 3],
            demotion: &[0.0; 3],
        },
        EVEN,
    );
    assert_eq!(order(&fused), [1, 2, 0]);
    let flat = fuse(
        &Signals {
            dense: &[0.4, 0.4, 0.4],
            chunk_words: &[0.0, 1.0, 3.0],
            file_words: &[0.0; 3],
            demotion: &[0.0; 3],
        },
        EVEN,
    );
    assert_eq!(
        order(&flat),
        [2, 1, 0],
        "equal cosines leave the words to decide"
    );
    assert_eq!(flat[0], 0.0);
}

#[test]
fn a_demoted_chunk_ranks_below_code_it_ties_with_but_not_below_far_worse_code() {
    let signals = |dense: &'static [f32], demotion: &'static [f32]| Signals {
        dense,
        chunk_words: &[0.0, 0.0, 0.0, 0.0],
        file_words: &[0.0, 0.0, 0.0, 0.0],
        demotion,
    };
    let test = &[TEST_DEMOTION, 0.0, 0.0, 0.0];
    let tie = fuse(&signals(&[0.5, 0.5, 0.1, 0.1], test), WEIGHTS);
    assert!(tie[1] > tie[0], "{tie:?}");
    let far = fuse(&signals(&[0.9, 0.1, 0.1, 0.1], test), WEIGHTS);
    assert!(far[0] > far[1], "{far:?}");
    let even = fuse(&signals(&[0.5, 0.5, 0.1, 0.1], &[0.0; 4]), WEIGHTS);
    assert_eq!(even[0], even[1]);
    let short = &[SHORT_DEMOTION, 0.0, 0.0, 0.0];
    let tie = fuse(&signals(&[0.5, 0.5, 0.1, 0.1], short), WEIGHTS);
    assert!(tie[1] > tie[0], "{tie:?}");
}

/// The cosines of ten chunks: the answer's first, then `next`, the rest 0.1.
fn ten(answer: f32, next: &[f32]) -> Vec<f32> {
    let mut dense = vec![answer];
    dense.extend_from_slice(next);
    dense.resize(10, 0.1);
    dense
}

#[test]
fn the_file_that_shares_the_most_words_does_not_bury_an_answer_far_ahead_in_meaning() {
    // The answer (0) sits in a file that shares none of the question's
    // words, 2.25 standard deviations of the cosine ahead of two chunks (1,
    // 2) of the file that shares the most; at the file's old weight of 2
    // every chunk of that file gained 2.5 to 3 and both passed it (#12).
    let dense = ten(0.9, &[0.35, 0.35]);
    let mut chunk_words = vec![0.0; 10];
    chunk_words[1..3].fill(2.0);
    let mut file_words = vec![1.0; 10];
    file_words[0] = 0.0;
    file_words[1..3].fill(4.0);
    let fused = fuse(
        &Signals {
            dense: &dense,
            chunk_words: &chunk_words,
            file_words: &file_words,
            demotion: &[0.0; 10],
        },
        WEIGHTS,
    );
    assert_eq!(order(&fused)[0], 0, "{fused:?}");
}

#[test]
fn a_short_chunk_well_ahead_in_meaning_stays_first() {
    // A constant or a type a question asks for, 1.56 standard deviations
    // of the cosine ahead of the next chunk: a demotion of 2 sank it, one
    // of 1 leaves it first (#12); a tie still goes to the longer chunk
    // (a_demoted_chunk_ranks_below_code_it_ties_with_but_not_below_far_worse_code).
    let dense = ten(0.9, &[0.5]);
    let mut demotions = vec![0.0; 10];
    demotions[0] = SHORT_DEMOTION;
    let fused = fuse(
        &Signals {
            dense: &dense,
            chunk_words: &[0.0; 10],
            file_words: &[0.0; 10],
            demotion: &demotions,
        },
        WEIGHTS,
    );
    assert_eq!(order(&fused)[0], 0, "{fused:?}");
}

#[test]
fn a_test_or_a_chunk_of_a_few_lines_loses_before_any_question() {
    let lines = |count: usize| Span {
        start_line: 10,
        end_line: 10 + count - 1,
        kind: "function".into(),
        name: "f".into(),
    };
    let long = lines(SHORT_CHUNK_LINES + 1);
    let short = lines(SHORT_CHUNK_LINES);
    assert_eq!(demotion(false, &long), 0.0, "code of four lines");
    assert_eq!(demotion(true, &long), TEST_DEMOTION, "a test");
    assert_eq!(demotion(false, &short), SHORT_DEMOTION, "three lines");
    assert_eq!(demotion(false, &lines(1)), SHORT_DEMOTION, "one line");
    assert_eq!(
        demotion(true, &short),
        TEST_DEMOTION + SHORT_DEMOTION,
        "a short test loses both"
    );
}

#[test]
fn tests_fixtures_and_stories_are_told_from_code() {
    for path in [
        "src/orders.spec.ts",
        "src/orders.test.tsx",
        "apps/web/e2e/login.ts",
        "src/__tests__/orders.ts",
        "libs/x/src/testing/fake-store.ts",
        "src/button.stories.ts",
        "test/fixtures/order.json",
        "src/__mocks__/fs.js",
        "apps/shop.e2e.ts",
        "src/split-fixtures.spec-helper.ts",
        "src/db.test-utils.ts",
        "pkg/orders/orders_test.go",
        "app/test_orders.py",
        "app/orders_test.py",
        "src/main/java/shop/OrdersTest.java",
        "src/main/java/shop/OrdersTests.java",
        "Shop/OrdersTest.cs",
        "Shop/OrdersTests.cs",
    ] {
        assert!(is_test(path), "{path}");
    }
    for path in [
        "src/orders.service.ts",
        "src/testimonials.ts",
        "src/latest/orders.ts",
        "src/spec.ts",
        "contest/rules.ts",
        "src/inspect-specs.ts",
        "pkg/orders/orders.go",
        "pkg/orders/latest.go",
        "app/latest.py",
        "app/contest.py",
        "app/testimony_view.go",
        "src/main/java/shop/Contest.java",
        "src/main/java/shop/Latest.java",
        "Shop/Contests.cs",
        "Shop/Tests.py.bak",
    ] {
        assert!(!is_test(path), "{path}");
    }
}

fn span(start_line: usize, name: &str) -> Span {
    Span {
        start_line,
        end_line: start_line,
        kind: "function".into(),
        name: name.into(),
    }
}

/// One file whose chunks are `texts`, embedded and counted alike.
fn indexed(path: &str, texts: &[&str]) -> Indexed {
    let spans: Vec<Span> = (0..texts.len()).map(|i| span(i + 1, texts[i])).collect();
    let vectors: Vec<Vec<f32>> = texts.iter().map(|text| bag_of_words(text)).collect();
    let chunks: Vec<Chunk> = spans
        .iter()
        .zip(texts)
        .map(|(span, text)| Chunk {
            span: span.clone(),
            text: (*text).into(),
        })
        .collect();
    Indexed {
        path: path.into(),
        vectors: FileVectors::new(FAKE_DIMS, spans, &vectors).unwrap(),
        terms: FileTerms::of(path, &chunks),
    }
}

#[test]
fn equal_scores_go_by_path_then_line() {
    let files = [
        indexed("b.ts", &["alpha", "alpha"]),
        indexed("a.ts", &["alpha", "alpha"]),
    ];
    let found = hits(
        &bag_of_words("alpha"),
        &query_terms("alpha"),
        &files,
        WEIGHTS,
        3,
    );
    let places: Vec<(&str, usize)> = found
        .iter()
        .map(|hit| (hit.path.as_str(), hit.span.start_line))
        .collect();
    assert_eq!(places, [("a.ts", 1), ("a.ts", 2), ("b.ts", 1)]);
}

#[test]
fn a_short_chunk_ranks_below_a_longer_one_it_ties_with() {
    let mut file = indexed("a.ts", &["alpha", "alpha"]);
    let spans = vec![
        span(1, "constant"),
        Span {
            start_line: 3,
            end_line: 3 + SHORT_CHUNK_LINES,
            ..span(3, "function")
        },
    ];
    let vectors = vec![bag_of_words("alpha"), bag_of_words("alpha")];
    file.vectors = FileVectors::new(FAKE_DIMS, spans, &vectors).unwrap();
    let found = hits(
        &bag_of_words("alpha"),
        &query_terms("alpha"),
        &[file],
        WEIGHTS,
        2,
    );
    let names: Vec<&str> = found.iter().map(|hit| hit.span.name.as_str()).collect();
    assert_eq!(
        names,
        ["function", "constant"],
        "a tie would put line 1 first"
    );
}

#[test]
fn a_chunk_missing_its_terms_still_ranks_by_meaning() {
    let mut file = indexed("a.ts", &["alpha", "beta"]);
    file.terms = FileTerms::default();
    let found = hits(
        &bag_of_words("beta"),
        &query_terms("beta"),
        &[file],
        WEIGHTS,
        2,
    );
    assert_eq!(found[0].span.name, "beta");
    assert_eq!(hits(&bag_of_words("x"), &[], &[], WEIGHTS, 2), []);
}

#[test]
fn the_words_of_a_file_lift_its_chunks_and_tests_sink() {
    let repo = TempRepo::new();
    repo.write(
        "src/lockout.ts",
        "/** Blocks an account after too many failed sign-in attempts. */\nexport function after(n) {\n  return n + 1;\n}\n",
    )
    .write(
        "src/lockout.spec.ts",
        "export function blocksAccountAfterFailedSignInAttempts() {\n  const account = signIn();\n  failed(account);\n  expect(account).toBeBlocked();\n}\n",
    )
    .write("src/color.ts", "export function mix(a, b) {\n  return a;\n}\n")
    .commit();
    let embedder = FakeEmbedder::new("fake");
    let search = repo.search(
        embedder,
        Arc::new(MemoryVectors::default()),
        Duration::from_secs(60),
    );
    let answer = search
        .search("block the account after failed sign-in attempts", None)
        .unwrap();
    assert!(
        answer.starts_with("src/lockout.ts:1-4  function  after  "),
        "{answer}"
    );
    assert!(
        answer
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("src/lockout.spec.ts"),
        "{answer}"
    );
}

#[test]
fn the_cosine_alone_ignores_words_and_demotions() {
    let signals = Signals {
        dense: &[0.41, 0.4, 0.3],
        chunk_words: &[0.0, 5.0, 5.0],
        file_words: &[0.0, 5.0, 5.0],
        demotion: &[TEST_DEMOTION, 0.0, 0.0],
    };
    assert_eq!(order(&fuse(&signals, COSINE_ALONE)), [0, 1, 2]);
    assert_eq!(order(&fuse(&signals, WEIGHTS)), [1, 2, 0]);
}
