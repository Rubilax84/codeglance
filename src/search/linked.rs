//! Resolve two common ambiguities in descriptive questions without changing
//! the candidate set. Exact lookups retain the original order.
use super::Hit;
use crate::{lexical::words, outlines::Outlines, repo::Repo, review::context};

pub(super) fn apply(repo: &Repo, outlines: &Outlines, query: &str, hits: &mut [Hit]) {
    if hits.len() < 2
        || query.split_whitespace().count() < 6
        || query.contains(['`', '"', '/', '\\'])
    {
        return;
    }
    let terms = words(query);
    let leader = &hits[0];
    let name = |h: &Hit| words(h.span.name.rsplit('.').next().unwrap_or_default());
    let matches = |h: &Hit, min: usize| {
        name(h).iter().any(|part| {
            terms
                .iter()
                .any(|t| t.len() >= min && (part == t || (t.len() >= 5 && part.ends_with(t))))
        })
    };
    // Multiple named constants from the same type suggest the question
    // describes their shared implementation. Keep both constants nearby.
    if leader.span.kind == "const"
        && matches(leader, 2)
        && let Some((owner, _)) = leader.span.name.rsplit_once('.')
        && hits.iter().skip(1).take(3).any(|h| {
            h.path == leader.path
                && h.span.kind == "const"
                && h.span.name != leader.span.name
                && h.span
                    .name
                    .rsplit_once('.')
                    .is_some_and(|(p, _)| p == owner)
                && matches(h, 2)
        })
        && let Some(i) = hits.iter().take(super::TOP).position(|h| {
            h.path == leader.path
                && h.span.name == owner
                && matches!(h.span.kind.as_str(), "struct" | "class" | "enum")
        })
    {
        promote(hits, i);
        return;
    }
    if matches(leader, 5) || !matches!(leader.span.kind.as_str(), "function" | "method") {
        return;
    }
    for (i, h) in hits.iter().enumerate().skip(1).take(3) {
        if leader.score - h.score > 0.65 {
            break;
        }
        if matches!(h.span.kind.as_str(), "function" | "method")
            && matches(h, 5)
            && !h.span.name.starts_with("tests.")
            && context::references(repo, outlines, h, leader).unwrap_or(false)
        {
            promote(hits, i);
            break;
        }
    }
}

fn promote(hits: &mut [Hit], i: usize) {
    hits[i].score = hits[0].score + 0.01;
    hits[..=i].rotate_right(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cache::MemoryCache,
        chunk::Span,
        outline::Outliners,
        repo::{LoneFile, RepoSource},
    };

    fn hit(name: &str, kind: &str, line: usize, score: f32) -> Hit {
        Hit {
            path: "logic.ts".into(),
            score,
            span: Span {
                start_line: line,
                end_line: line,
                name: name.into(),
                kind: kind.into(),
            },
        }
    }

    #[test]
    fn a_named_caller_needs_a_real_reference_and_a_close_score() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("logic.ts");
        let outlines = Outlines::new(Box::new(MemoryCache::default()), Outliners::code());
        let best = |body: &str, query: &str, score| {
            std::fs::write(
                &file,
                format!("function helper() {{return 1;}}\nfunction payment() {{ {body} }}\n"),
            )
            .unwrap();
            let repo = LoneFile::at(&file).unwrap().scan().unwrap();
            let mut hits = [
                hit("helper", "function", 1, 4.),
                hit("payment", "function", 2, score),
            ];
            apply(&repo, &outlines, query, &mut hits);
            hits[0].span.name.clone()
        };
        let query = "where is payment sent to the bank";
        assert_eq!(best("return helper();", query, 3.6), "payment");
        assert_eq!(best("return 'helper()';", query, 3.6), "helper");
        assert_eq!(best("return helper();", query, 2.), "helper");
        assert_eq!(best("return helper();", "payment", 3.6), "helper");
    }

    #[test]
    fn only_multiple_matching_members_promote_their_owner() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("logic.ts");
        std::fs::write(&file, "").unwrap();
        let repo = LoneFile::at(&file).unwrap().scan().unwrap();
        let outlines = Outlines::new(Box::new(MemoryCache::default()), Outliners::code());
        let mut hits = [
            hit("Limits.FLOOR", "const", 2, 4.),
            hit("Limits.CEILING", "const", 3, 3.),
            hit("Limits", "class", 1, 2.),
        ];
        apply(
            &repo,
            &outlines,
            "where do we specify the floor value",
            &mut hits,
        );
        assert_eq!(hits[0].span.name, "Limits.FLOOR");
        apply(
            &repo,
            &outlines,
            "where do we specify floor and ceiling values",
            &mut hits,
        );
        assert_eq!(hits[0].span.name, "Limits");
        assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
    }
}
