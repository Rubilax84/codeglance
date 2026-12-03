//! What `similar` lists and how it prints it: shapes beside shapes only,
//! and one header per file with neighbours in the same directory shortened.

use codeglance::chunk::Span;
use codeglance::render;
use codeglance::search::Hit;
use codeglance::similar::{
    FLOOR, Finding, Neighbours, Probe, Report, SHAPE_KINDS, SHORT_FLOOR, floor_for, is_shape,
};
use codeglance::vectors::FileVectors;

const DIMS: usize = 2;

fn span(kind: &str, name: &str, start: usize, end: usize) -> Span {
    Span {
        start_line: start,
        end_line: end,
        kind: kind.into(),
        name: name.into(),
    }
}

/// A unit vector `cosine` away from (1, 0).
fn at(cosine: f32) -> Vec<f32> {
    vec![cosine, (1.0 - cosine * cosine).sqrt()]
}

fn probe(kind: &str) -> Probe {
    Probe {
        path: "src/new.ts".into(),
        span: span(kind, "fresh", 1, 20),
        vector: vec![1.0, 0.0],
    }
}

/// One file per stored chunk, so one-per-file never hides any of them.
fn stored(chunks: &[(&str, &str, f32)]) -> Neighbours {
    let files = chunks
        .iter()
        .map(|&(kind, name, cosine)| {
            let spans = vec![span(kind, name, 1, 20)];
            let vectors = FileVectors::new(DIMS, spans, &[at(cosine)]).unwrap();
            (format!("src/{name}.ts"), vectors)
        })
        .collect();
    Neighbours::new(files)
}

fn names(hits: &[Hit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.span.name.as_str()).collect()
}

#[test]
fn a_shape_lists_only_a_near_copy_of_another_shape() {
    let neighbours = stored(&[
        ("interface", "twinShape", 0.95),
        ("interface", "likeShape", 0.8),
        ("function", "closeFunction", 0.97),
        ("type", "twinType", 0.92),
    ]);
    for kind in SHAPE_KINDS {
        let found = neighbours.closest(&[probe(kind)]);
        assert_eq!(names(&found[0]), ["twinShape", "twinType"], "{kind}");
    }
}

#[test]
fn behaviour_never_lists_a_shape_however_close() {
    let neighbours = stored(&[
        ("interface", "closeShape", 0.99),
        ("function", "likeFunction", 0.5),
        ("const", "arrowFunction", 0.6),
        ("enum", "closeEnum", 0.95),
    ]);
    for kind in ["function", "method", "class", "const"] {
        let found = neighbours.closest(&[probe(kind)]);
        assert_eq!(
            names(&found[0]),
            ["arrowFunction", "likeFunction"],
            "{kind}"
        );
    }
}

#[test]
fn only_interfaces_types_and_enums_are_shapes() {
    for kind in ["interface", "type", "enum"] {
        assert!(is_shape(&span(kind, "x", 1, 20)), "{kind}");
        assert_eq!(floor_for(&span(kind, "x", 1, 20)), SHORT_FLOOR, "{kind}");
    }
    for kind in ["function", "method", "class", "const", "constructor"] {
        assert!(!is_shape(&span(kind, "x", 1, 20)), "{kind}");
        assert_eq!(floor_for(&span(kind, "x", 1, 20)), FLOOR, "{kind}");
    }
    assert_eq!(
        floor_for(&span("function", "x", 4, 5)),
        SHORT_FLOOR,
        "short"
    );
}

fn hit(path: &str, name: &str, score: f32) -> Hit {
    Hit {
        path: path.into(),
        span: span("function", name, 3, 9),
        score,
    }
}

fn finding(path: &str, name: &str, start: usize, neighbours: Vec<Hit>) -> Finding {
    Finding {
        path: path.into(),
        span: span("function", name, start, start + 4),
        neighbours,
    }
}

#[test]
fn a_file_is_named_once_and_a_neighbour_beside_it_is_shortened() {
    let report = Report {
        findings: vec![
            finding(
                "libs/a/plates.ts",
                "onPlates",
                2,
                vec![
                    hit("libs/a/split.ts", "splitPlates", 0.78),
                    hit("libs/b/plates.ts", "filePlates", 0.6),
                    hit("libs/a/deep/x.ts", "deeper", 0.5),
                ],
            ),
            finding("libs/a/plates.ts", "lonely", 10, Vec::new()),
            finding(
                "libs/a/plates.ts",
                "boxPlates",
                20,
                vec![hit("libs/a/split.ts", "splitPlates", 0.7)],
            ),
            finding("top.ts", "atRoot", 1, vec![hit("other.ts", "beside", 0.9)]),
        ],
        unindexed: 0,
    };
    assert_eq!(
        render::similar(&report),
        [
            "libs/a/plates.ts",
            "  2-6 onPlates",
            "    0.78 ./split.ts:3-9 splitPlates",
            "    0.60 libs/b/plates.ts:3-9 filePlates",
            "    0.50 libs/a/deep/x.ts:3-9 deeper",
            "  20-24 boxPlates",
            "    0.70 ./split.ts:3-9 splitPlates",
            "top.ts",
            "  1-5 atRoot",
            "    0.90 ./other.ts:3-9 beside",
        ]
        .join("\n")
    );
}
