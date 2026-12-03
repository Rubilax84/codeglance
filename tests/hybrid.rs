mod support;

use codeglance::chunk::{Chunk, Span};
use codeglance::lexical::{FileTerms, query_terms};
use codeglance::search::{Indexed, Signals, WEIGHTS, Weights, fuse, hits, is_test};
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
            demoted: &[false; 3],
        },
        EVEN,
    );
    assert_eq!(order(&fused), [0, 1, 2], "{fused:?}");
    let words_win = fuse(
        &Signals {
            dense: &[0.31, 0.3, 0.1],
            chunk_words: &[0.0, 4.0, 0.0],
            file_words: &[0.0, 1.0, 0.0],
            demoted: &[false; 3],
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
            demoted: &[false; 3],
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
            demoted: &[false; 3],
        },
        EVEN,
    );
    assert_eq!(order(&fused), [1, 2, 0]);
    let flat = fuse(
        &Signals {
            dense: &[0.4, 0.4, 0.4],
            chunk_words: &[0.0, 1.0, 3.0],
            file_words: &[0.0; 3],
            demoted: &[false; 3],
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
fn a_test_ranks_below_code_it_ties_with_but_not_below_far_worse_code() {
    let signals = |dense: &'static [f32]| Signals {
        dense,
        chunk_words: &[0.0, 0.0, 0.0, 0.0],
        file_words: &[0.0, 0.0, 0.0, 0.0],
        demoted: &[true, false, false, false],
    };
    let tie = fuse(&signals(&[0.5, 0.5, 0.1, 0.1]), WEIGHTS);
    assert!(tie[1] > tie[0], "{tie:?}");
    let far = fuse(&signals(&[0.9, 0.1, 0.1, 0.1]), WEIGHTS);
    assert!(far[0] > far[1], "{far:?}");
    let off = Weights {
        demotion: 0.0,
        ..WEIGHTS
    };
    let even = fuse(&signals(&[0.5, 0.5, 0.1, 0.1]), off);
    assert_eq!(even[0], even[1]);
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
        "export function blocksAccountAfterFailedSignInAttempts() {}\n",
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
