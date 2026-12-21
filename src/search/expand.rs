//! Supplement a description with vocabulary actually used in nearby
//! declarations. Never rewrite the embedded question or an exact identifier.
use super::Hit;
use crate::lexical::{parts, words};
use std::collections::BTreeSet;

const GROUPS: &[&[&str]] = &[
    &["config", "configuration", "settings", "cfg"],
    &["directory", "folder", "dir"],
    &["database", "db"],
    &["authentication", "authenticate", "auth"],
    &["authorization", "permission", "permit"],
    &["request", "req"],
    &["response", "reply", "resp"],
    &["message", "msg"],
    &["argument", "parameter", "arg", "param"],
    &["cache", "memoize", "memo"],
    &["exception", "error", "err"],
    &["delete", "remove", "erase"],
    &["save", "persist", "store"],
    &["load", "read", "fetch"],
    &["create", "build", "make"],
    &["decode", "deserialize", "unmarshal"],
    &["encode", "serialize", "marshal"],
    &["separator", "delimiter", "boundary"],
    &["validate", "verify", "check"],
    &["address", "url", "uri"],
    &["content", "media", "mime"],
    &["pattern", "regex", "regexp"],
    &["connection", "conn"],
    &["timestamp", "time"],
    &["environment", "env"],
    &["maximum", "max"],
    &["minimum", "min"],
];

pub(super) fn apply(query: &str, hits: &mut [Hit]) {
    if hits.len() < 2 || !query.contains(' ') || query.contains(['`', '"', '/', '\\']) {
        return;
    }
    let tokens = words(query);
    if tokens.len() < 2 || tokens.len() > 48 {
        return;
    }
    let mut aliases = BTreeSet::new();
    for group in GROUPS {
        if tokens.iter().any(|t| group.contains(&t.as_str())) {
            aliases.extend(
                group
                    .iter()
                    .copied()
                    .filter(|s| !tokens.iter().any(|t| t == s)),
            );
        }
    }
    let mut initials = BTreeSet::new();
    for n in 3..=5 {
        for phrase in tokens.windows(n) {
            if phrase.iter().all(|w| w.is_ascii() && w.len() >= 2) {
                initials.insert(
                    phrase
                        .iter()
                        .map(|w| w.as_bytes()[0] as char)
                        .collect::<String>(),
                );
            }
        }
    }
    if initials.is_empty() && aliases.is_empty() {
        return;
    }
    let best = hits[0].score;
    let n = hits
        .iter()
        .take(super::TOP)
        .take_while(|h| best - h.score < 0.6)
        .count();
    for hit in &mut hits[..n] {
        let name = hit.span.name.rsplit('.').next().unwrap_or_default();
        let acronym = name
            .split(|c: char| !c.is_alphanumeric())
            .flat_map(parts)
            .any(|w| {
                w.len() >= 3
                    && w.bytes().all(|c| c.is_ascii_uppercase())
                    && initials.contains(&w.to_ascii_lowercase())
            });
        let terms = words(name);
        let related = terms
            .iter()
            .filter(|w| aliases.contains(w.as_str()))
            .collect::<BTreeSet<_>>()
            .len();
        let anchor = terms.iter().any(|w| tokens.contains(w));
        // Require two independent clues for ordinary synonym matches.
        if acronym || related >= 2 || (anchor && related > 0) {
            hit.score += 0.55;
        }
    }
    hits[..n].sort_by(|a, b| b.score.total_cmp(&a.score));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Span;
    fn best(query: &str, name: &str) -> String {
        let hit = |name: &str, score| Hit {
            score,
            path: "lib.rs".into(),
            span: Span {
                name: name.into(),
                kind: "function".into(),
                start_line: 1,
                end_line: 2,
            },
        };
        let mut hits = [hit("leader", 3.0), hit(name, 2.7)];
        apply(query, &mut hits);
        hits[0].span.name.clone()
    }

    #[test]
    fn abbreviations_need_support_and_quotes_stay_literal() {
        assert_eq!(
            best("refresh authorization token", "refreshPermission"),
            "refreshPermission"
        );
        assert_eq!(best("database connection timeout", "dbConn"), "dbConn");
        assert_eq!(best("json web token", "verifyJWT"), "verifyJWT");
        assert_eq!(best("database connection timeout", "dbUser"), "leader");
        assert_eq!(best("check `database connection`", "dbConn"), "leader");
    }
}
