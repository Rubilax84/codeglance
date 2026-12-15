//! Which files to look at and which of their lines: those a change since
//! a ref touched, or every line of the files named.

use super::outside;
use crate::chunk::Span;
use crate::diff::{self, Lines};
use crate::repo::{Repo, Target as Known};
use crate::search::is_test;
use anyhow::Result;
use std::path::Path;

/// What to find similar code for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changes {
    /// The code a change since this git ref added or rewrote.
    Since(String),
    /// Every chunk of these files or directories.
    Files(Vec<String>),
}

/// Where a file's text comes from.
#[derive(Debug)]
pub enum Origin {
    /// A file git knows, read through the repository's guard.
    Repo,
    /// A file outside every repository, named on the command line.
    Outside(Vec<u8>),
}

/// A file to probe and the lines of it that count (`None`: all of them).
#[derive(Debug)]
pub struct Target {
    pub path: String,
    pub origin: Origin,
    pub lines: Option<Vec<Lines>>,
}

impl Target {
    /// Whether a chunk on `start..=end` is one the change touched.
    fn touches(&self, start: usize, end: usize) -> bool {
        self.lines
            .as_ref()
            .is_none_or(|lines| lines.iter().any(|l| l.overlaps(start, end)))
    }

    /// Whether the change touched a line of the chunk on `span` that no
    /// other chunk of `spans` (the file's) nested in it covers: a class's
    /// chunk holds its methods' lines too (#16), and a change to a method
    /// is that method's, not a rewrite of the class.
    pub fn touches_own(&self, span: &Span, spans: &[Span]) -> bool {
        let mut nested: Vec<&Span> = spans
            .iter()
            .filter(|n| span.start_line <= n.start_line && n.end_line <= span.end_line)
            .filter(|n| (n.start_line, n.end_line) != (span.start_line, span.end_line))
            .collect();
        nested.sort_by_key(|n| n.start_line);
        let mut from = span.start_line;
        for inner in nested {
            if inner.start_line > from && self.touches(from, inner.start_line - 1) {
                return true;
            }
            from = from.max(inner.end_line + 1);
        }
        from <= span.end_line && self.touches(from, span.end_line)
    }
}

/// The files of `changes` that `reads` accepts (source an outliner reads).
pub fn collect(
    repo: &Repo,
    changes: &Changes,
    reads: &dyn Fn(&str) -> bool,
) -> Result<Vec<Target>> {
    let mut targets = Vec::new();
    match changes {
        Changes::Since(reference) => {
            for (path, lines) in diff::since(repo, reference)? {
                if repo.blob(&path).is_some() && probed(&path, reads) {
                    targets.push(known(path, Some(lines)));
                }
            }
        }
        Changes::Files(inputs) => {
            for input in inputs {
                named(repo, input, reads, &mut targets)?;
            }
        }
    }
    Ok(targets)
}

/// A path git knows goes through the guard; anything else is read only
/// when it is absolute and lies outside every repository (a relative path
/// means one in the repository, as everywhere in codeglance).
fn named(
    repo: &Repo,
    input: &str,
    reads: &dyn Fn(&str) -> bool,
    targets: &mut Vec<Target>,
) -> Result<()> {
    match repo.resolve(input) {
        Ok(Known::File(path)) => targets.extend(probed(&path, reads).then(|| known(path, None))),
        Ok(Known::Dir(dir)) => targets.extend(
            repo.files_under(&dir)
                .filter(|(path, _)| probed(path, reads))
                .map(|(path, _)| known(path.to_owned(), None)),
        ),
        Err(_) if Path::new(input).is_absolute() && reads(input) => targets.push(Target {
            path: input.to_owned(),
            origin: Origin::Outside(outside::read(input)?),
            lines: None,
        }),
        Err(error) => return Err(error),
    }
    Ok(())
}

/// A repository file worth probing: source, and not a test, spec, story,
/// fixture or mock, whose likeness to the code it exercises is expected.
fn probed(path: &str, reads: &dyn Fn(&str) -> bool) -> bool {
    reads(path) && !is_test(path)
}

fn known(path: String, lines: Option<Vec<Lines>>) -> Target {
    Target {
        path,
        origin: Origin::Repo,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start_line: usize, end_line: usize) -> Span {
        Span {
            start_line,
            end_line,
            kind: "class".into(),
            name: "Cart".into(),
        }
    }

    fn changed(lines: &[(usize, usize)]) -> Target {
        let lines = lines.iter().map(|&(start, end)| Lines { start, end });
        known("src/cart.ts".into(), Some(lines.collect()))
    }

    /// A class on 1..=12 with methods on 3..=5 and 7..=11.
    fn class() -> Vec<Span> {
        vec![span(1, 12), span(3, 5), span(7, 11)]
    }

    #[test]
    fn a_change_inside_a_method_is_not_its_class_s() {
        let spans = class();
        let target = changed(&[(4, 4), (8, 10)]);
        assert!(!target.touches_own(&spans[0], &spans));
        assert!(target.touches_own(&spans[1], &spans));
        assert!(target.touches_own(&spans[2], &spans));
    }

    #[test]
    fn a_change_to_a_line_of_the_class_outside_its_methods_is_the_class_s() {
        let spans = class();
        for line in [1, 2, 6, 12] {
            let target = changed(&[(line, line)]);
            assert!(target.touches_own(&spans[0], &spans), "line {line}");
            assert!(!target.touches_own(&spans[1], &spans), "line {line}");
        }
    }

    #[test]
    fn a_chunk_on_the_same_lines_as_another_is_not_nested_in_it() {
        let spans = vec![span(1, 1), span(1, 1)];
        assert!(changed(&[(1, 1)]).touches_own(&spans[0], &spans));
    }

    #[test]
    fn a_class_its_methods_fill_whole_has_no_line_of_its_own() {
        let spans = vec![span(1, 4), span(1, 2), span(3, 4)];
        assert!(
            !changed(&[(1, 6)]).touches_own(&spans[0], &spans),
            "nor the lines after it"
        );
    }

    #[test]
    fn a_line_of_a_chunk_nested_twice_is_not_the_outer_one_s() {
        let spans = vec![span(1, 12), span(3, 10), span(4, 5)];
        assert!(!changed(&[(8, 8)]).touches_own(&spans[0], &spans));
        assert!(changed(&[(11, 11)]).touches_own(&spans[0], &spans));
    }

    #[test]
    fn every_chunk_of_a_file_named_whole_is_touched() {
        let spans = class();
        let target = known("src/cart.ts".into(), None);
        assert!(spans.iter().all(|s| target.touches_own(s, &spans)));
    }

    #[test]
    fn a_chunk_with_nothing_nested_is_touched_by_any_line_of_it() {
        let spans = vec![span(1, 3), span(5, 9)];
        assert!(changed(&[(9, 12)]).touches_own(&spans[1], &spans));
        assert!(!changed(&[(4, 4)]).touches_own(&spans[1], &spans));
    }
}
