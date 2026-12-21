//! A bounded second pass. The first pass supplies semantic relevance;
//! only the requested kind of declaration or executable evidence adds weight.
use super::{Hit, Indexed, identifier::Identifier, prior};
use crate::{
    cache_dir::CacheDir,
    lexical, named,
    outline::Outliners,
    regions::{CodeRegions, DiskRegions, Regions},
    repo::Repo,
};
use std::collections::BTreeSet;

const POOL: usize = 64;
const INSPECT: usize = 8;
// The first three drive context, hook suggestions and the dependency walk.
const KEEP: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Strategy {
    Direct,
    Declaration(&'static [&'static str]),
    Failure,
    Branch,
    Call,
    General,
}

impl Strategy {
    pub(super) fn choose(query: &str) -> Self {
        if query.contains(['`', '"', '/', '\\', '_'])
            || query
                .as_bytes()
                .windows(2)
                .any(|p| p[0].is_ascii_lowercase() && p[1].is_ascii_uppercase())
            || prior::asks_for_tests(query)
            || query.split_whitespace().count() < 3
        {
            return Self::Direct;
        }
        let q = lexical::words(query);
        let has = |options: &[&str]| q.iter().any(|w| options.contains(&w.as_str()));
        if has(&["interface", "trait", "contract", "protocol"]) {
            return Self::Declaration(&["interface", "trait", "type"]);
        }
        if has(&["class"]) {
            return Self::Declaration(&["class"]);
        }
        if has(&["enum", "outcome", "variant"]) {
            return Self::Declaration(&["enum", "type"]);
        }
        if has(&["architecture", "module", "entrypoint", "component"]) {
            return Self::Declaration(&["module", "class", "interface", "struct", "trait"]);
        }
        if has(&[
            "throw",
            "raise",
            "panic",
            "reject",
            "refuse",
            "fail",
            "error",
            "exception",
        ]) {
            return Self::Failure;
        }
        if has(&[
            "return", "check", "validate", "detect", "classify", "decide", "allow", "skip",
            "filter",
        ]) {
            return Self::Branch;
        }
        if q.first().is_some_and(|w| w == "call")
            || has(&[
                "invoke", "dispatch", "route", "write", "read", "save", "load", "send", "fetch",
                "parse", "convert", "encode", "decode",
            ])
        {
            return Self::Call;
        }
        Self::General
    }

    pub(super) fn pool(self, limit: usize) -> usize {
        if self == Self::Direct {
            limit
        } else {
            limit.max(POOL)
        }
    }

    // The cached bag only schedules reads. A comment may contain "throw",
    // so the source pass verifies code regions before assigning a bonus.
    fn shortlist(self, files: &[Indexed], hits: &[Hit]) -> Vec<usize> {
        let signals: &[&str] = match self {
            Self::Failure => &["throw", "raise", "panic", "err", "bail", "ensure"],
            Self::Branch => &["return", "switch", "match", "case", "true", "false"],
            Self::Call => {
                return hits
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| {
                        matches!(h.span.kind.as_str(), "function" | "method" | "constructor")
                    })
                    .take(INSPECT)
                    .map(|(i, _)| i)
                    .collect();
            }
            _ => return Vec::new(),
        };
        let mut candidates = Vec::new();
        for (i, h) in hits.iter().enumerate() {
            if !matches!(
                h.span.kind.as_str(),
                "function" | "method" | "constructor" | "const"
            ) || prior::is_test(&h.path)
            {
                continue;
            }
            let Some(f) = files.iter().find(|f| f.path == h.path) else {
                continue;
            };
            let Some(bag) = f
                .vectors
                .spans()
                .iter()
                .position(|s| *s == h.span)
                .and_then(|n| f.terms.bags().get(n))
            else {
                continue;
            };
            let weight = signals
                .iter()
                .map(|w| bag.count(lexical::term(w)).min(5))
                .sum::<u32>();
            if weight > 0 {
                candidates.push((std::cmp::Reverse(weight), i));
            }
        }
        candidates.sort_unstable();
        candidates
            .into_iter()
            .take(INSPECT)
            .map(|(_, i)| i)
            .collect()
    }

    pub(super) fn refine(self, repo: &Repo, query: &str, files: &[Indexed], hits: &mut [Hit]) {
        if self == Self::Direct
            || hits.len() <= KEEP
            || Identifier::parse(query).is_some_and(|id| {
                hits.iter()
                    .take(super::TOP)
                    .any(|h| id.bonus(&h.span) > 0.0)
            })
        {
            return;
        }
        let terms = lexical::words(query)
            .into_iter()
            .filter(|w| w.len() >= 4)
            .take(40)
            .collect::<BTreeSet<_>>();
        let regions = std::cell::OnceCell::new();
        let owners = hits
            .iter()
            .take(2)
            .filter_map(|h| {
                let (owner, _) = h.span.name.rsplit_once('.')?;
                matches!(h.span.kind.as_str(), "method" | "constructor")
                    .then(|| (h.path.clone(), owner.to_owned()))
            })
            .collect::<BTreeSet<_>>();
        let ceiling = hits[KEEP - 1].score;
        let hits = &mut hits[KEEP..];
        // Evidence should change an established list only when it brings
        // a new candidate into view. Keep original scores for a no-op.
        let original = hits.iter().map(|h| h.score).collect::<Vec<_>>();
        let inspect = self.shortlist(files, hits);
        for (i, h) in hits.iter_mut().enumerate() {
            if prior::is_test(&h.path) || h.span.name.starts_with("tests.") {
                continue;
            }
            let kind = h.span.kind.as_str();
            if matches!(kind, "class" | "struct" | "impl")
                && matches!(self, Self::Call | Self::Declaration(_))
                && owners
                    .iter()
                    .any(|(path, name)| path == &h.path && name == &h.span.name)
            {
                h.score += 0.65;
            }
            if let Self::Declaration(kinds) = self {
                if kinds.contains(&kind) {
                    h.score += 1.0;
                }
                continue;
            }
            if !matches!(kind, "function" | "method" | "constructor" | "const") {
                continue;
            }
            let name = lexical::words(&h.span.name);
            let anchors = name
                .iter()
                .filter(|w| terms.contains(*w))
                .collect::<BTreeSet<_>>()
                .len();
            if anchors >= 2 {
                h.score += 0.30;
            }
            if !inspect.contains(&i) {
                continue;
            }

            let cache = regions.get_or_init(|| {
                CodeRegions::new(
                    Box::new(DiskRegions::new(&CacheDir::of(repo.root()))),
                    Outliners::code(),
                )
            });
            if let Ok(bytes) = repo.read(&h.path)
                && let Some(mask) = cache.of(repo, &h.path, &bytes)
                && let Ok(text) = std::str::from_utf8(&bytes)
                && evidence(self, text, &mask, h, &terms)
            {
                h.score += 0.48;
            }
        }
        let visible = super::TOP - KEEP;
        if hits.len() > visible {
            let cutoff = hits[..visible]
                .iter()
                .map(|h| h.score)
                .fold(f32::INFINITY, f32::min);
            if hits[visible..].iter().all(|h| h.score <= cutoff) {
                for (h, score) in hits.iter_mut().zip(original) {
                    h.score = score;
                }
                return;
            }
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        for h in hits.iter_mut().take_while(|h| h.score > ceiling) {
            h.score = ceiling;
        }
    }
}

fn evidence(
    strategy: Strategy,
    text: &str,
    mask: &Regions,
    h: &Hit,
    terms: &BTreeSet<String>,
) -> bool {
    let mut guard = false;
    let mut returns = false;
    let mut failure = false;
    let mut call = false;
    let mut offset = 0;
    for (i, line) in text.split_inclusive('\n').enumerate().take(h.span.end_line) {
        let base = offset;
        offset += line.len();
        if i + 1 < h.span.start_line {
            continue;
        }
        for (pos, w) in named::words(line) {
            let at = base + pos;
            if mask.is_prose(at) || mask.is_import(at) {
                continue;
            }
            guard |= matches!(w, "if" | "match" | "switch" | "unless" | "case");
            returns |= matches!(
                w,
                "return" | "yield" | "Some" | "None" | "Ok" | "true" | "false"
            );
            failure |= matches!(w, "throw" | "raise" | "panic" | "Err" | "bail" | "ensure");
            if line[pos + w.len()..].trim_start().starts_with('(')
                && Some(w) != h.span.name.rsplit('.').next()
                && lexical::words(w).iter().any(|part| terms.contains(part))
            {
                call = true;
            }
        }
    }
    match strategy {
        Strategy::Failure => failure && (guard || call),
        Strategy::Branch => guard && returns,
        Strategy::Call => call,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Span;

    #[test]
    fn descriptive_queries_expand_but_literals_and_test_requests_keep_their_ranker() {
        for query in [
            "Store.save",
            "where do we use saveRecord",
            "how to use read_file",
            "tests for payment",
            "where is `cancel` called",
            "src/cart.ts",
        ] {
            assert_eq!(Strategy::choose(query).pool(10), 10, "{query}");
        }
        assert_eq!(
            Strategy::choose("classify the supplied input"),
            Strategy::Branch
        );
        assert_eq!(
            Strategy::choose("raise an error on invalid input"),
            Strategy::Failure
        );
        assert_eq!(Strategy::choose("call the payment gateway"), Strategy::Call);
        assert_eq!(
            Strategy::choose("legacy class for document generation"),
            Strategy::Declaration(&["class"])
        );
        assert_eq!(
            Strategy::choose("module containing application startup").pool(10),
            64
        );
    }

    fn hit(name: &str, kind: &str, score: f32) -> Hit {
        Hit {
            path: "cart.ts".into(),
            span: Span {
                start_line: 1,
                end_line: 1,
                kind: kind.into(),
                name: name.into(),
            },
            score,
        }
    }

    #[test]
    fn behavior_needs_code_within_the_candidate() {
        let grammar = Outliners::code().grammar("cart.ts").unwrap();
        let h = hit("checkout", "function", 1.);
        let matches = |mode, source: &str| {
            evidence(
                mode,
                source,
                &crate::regions::read(&grammar, source),
                &h,
                &BTreeSet::from(["payment".into()]),
            )
        };
        let decoy = "function checkout(){ /* if (x) throw error */ return 'payment()'; }\nif (x) throw payment()";
        for mode in [Strategy::Branch, Strategy::Failure, Strategy::Call] {
            assert!(!matches(mode, decoy));
        }
        assert!(matches(
            Strategy::Failure,
            "function checkout(){ if (x) throw Error(); }"
        ));
        assert!(matches(
            Strategy::Branch,
            "function checkout(){ if (x) return true; }"
        ));
        assert!(matches(
            Strategy::Call,
            "function checkout(){ submitPayment(); }"
        ));
    }

    #[test]
    fn a_declaration_outside_the_ten_can_enter_the_result() {
        use crate::repo::{LoneFile, RepoSource};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cart.ts");
        std::fs::write(&path, "").unwrap();
        let repo = LoneFile::at(&path).unwrap().scan().unwrap();
        let mut hits: Vec<_> = (0..20)
            .map(|i| hit(&format!("select{i}"), "function", 2.))
            .collect();
        hits.push(hit("Store", "interface", 1.5));
        let query = "interface responsible for storage";
        Strategy::choose(query).refine(&repo, query, &[], &mut hits);
        assert_eq!(hits[0].span.name, "select0");
        assert_eq!(hits[KEEP].span.name, "Store");
        let stable = hits.clone();
        Strategy::choose(query).refine(&repo, query, &[], &mut hits);
        assert_eq!(hits, stable, "no new candidate, preserve ranks and scores");
    }
}
