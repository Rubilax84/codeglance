//! The definitions a name is looked up among, shared by every question
//! asked of one name: `find`, `read` and `uses` all start from the code
//! files of a scope and the definitions their outlines hold.

use crate::body::Wanted;
use crate::find::{self, Definition};
use crate::outline::SymbolKind;
use crate::outlines::Outlines;
use crate::render;
use crate::repo::Repo;
use crate::scope;
use crate::several::{Answer, Status};
use crate::unsearched::Unsearched;
use anyhow::Result;

/// The code files of `target` (the whole repository without one), the
/// files a definition is looked for in, resolved once for every name of a
/// call.
pub fn code_files(outlines: &Outlines, repo: &Repo, target: Option<&str>) -> Result<Vec<String>> {
    Ok(scope::paths(repo, target)?
        .into_iter()
        .filter(|path| outlines.defines(path))
        .collect())
}

/// Every definition whose name starts with `name`, from the outlines of
/// the `code` files, through the same cache, and those of them too large
/// to outline or unreadable; a document is not opened.
pub fn definitions(
    outlines: &Outlines,
    repo: &Repo,
    name: &str,
    code: &[String],
) -> Result<(Vec<Definition>, Unsearched)> {
    let found = outlines.each(repo, code, |path, outline| {
        (
            find::matches(name, path, &outline.symbols),
            outline.parsed_as,
            outline.parse_errors,
        )
    })?;
    let mut definitions = Vec::new();
    let mut unsearched = Unsearched::default();
    for (path, (matched, parsed_as, parse_errors)) in code.iter().zip(found) {
        definitions.extend(matched);
        unsearched.note(path, &parsed_as);
        if parse_errors {
            unsearched.note_parse_errors(path);
        }
    }
    Ok((definitions, unsearched))
}

/// The definitions named exactly as asked, or why there are none.
pub enum Exact {
    Some {
        /// Best first, at most `find::FIND_MAX`.
        kept: Vec<Definition>,
        /// How many there are, those past `kept` included.
        total: usize,
        unsearched: Unsearched,
    },
    /// The answer to give: nothing of that name, and the names that start
    /// with it.
    None(Answer),
}

impl Exact {
    /// The status of the name: one definition answers it, several do not
    /// choose between them.
    pub fn status(&self) -> Status {
        match self {
            Exact::Some { kept, total, .. } if total > &kept.len() => Status::Ambiguous,
            Exact::Some { kept, .. } => status_of(kept),
            Exact::None(_) => Status::Missing,
        }
    }
}

/// The status of a name that has `definitions`: an `impl` block of a type
/// is not another definition of it, so a struct and its impls are one
/// answer. Only impls: each is one.
pub fn status_of(definitions: &[Definition]) -> Status {
    let others = definitions
        .iter()
        .filter(|d| d.kind != SymbolKind::Impl)
        .count();
    match others {
        0 => Status::of_count(definitions.len()),
        n => Status::of_count(n),
    }
}

/// The definitions of `asked`, a name or `Class.method`, among `code`.
pub fn exact(outlines: &Outlines, repo: &Repo, asked: &str, code: &[String]) -> Result<Exact> {
    let wanted = Wanted::parse(asked);
    let (found, unsearched) = definitions(outlines, repo, wanted.name, code)?;
    let (exact, others): (Vec<_>, Vec<_>) = found
        .into_iter()
        .partition(|definition| wanted.is(definition));
    if exact.is_empty() {
        let (kept, total) = find::rank(wanted.name, others);
        let text = render::no_exact(asked, wanted.name, &kept, total);
        return Ok(Exact::None(Answer {
            text: unsearched.after_nothing_found(text),
            missing: Some(unsearched.after_nothing_found(render::no_exact_line(asked, total))),
            status: Status::Missing,
        }));
    }
    let (kept, total) = find::rank(wanted.name, exact);
    Ok(Exact::Some {
        kept,
        total,
        unsearched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(kind: SymbolKind) -> Definition {
        Definition {
            path: "a.rs".into(),
            line: 1,
            end_line: 2,
            kind,
            name: "Cart".into(),
            parent: None,
            name_line: None,
        }
    }

    fn some(kept: Vec<Definition>, total: usize) -> Exact {
        Exact::Some {
            kept,
            total,
            unsearched: Unsearched::default(),
        }
    }

    #[test]
    fn a_type_and_its_impl_blocks_are_one_answer_two_types_are_not() {
        let (class, other, imp) = (SymbolKind::Class, SymbolKind::Struct, SymbolKind::Impl);
        let status = |kinds: &[SymbolKind]| {
            status_of(&kinds.iter().map(|k| definition(*k)).collect::<Vec<_>>())
        };
        assert_eq!(status(&[]), Status::Missing);
        assert_eq!(status(&[class]), Status::Answered);
        assert_eq!(status(&[other, imp, imp]), Status::Answered);
        assert_eq!(status(&[class, other, imp]), Status::Ambiguous);
        assert_eq!(status(&[imp]), Status::Answered, "an impl alone");
        assert_eq!(status(&[imp, imp]), Status::Ambiguous, "impls alone");
    }

    #[test]
    fn more_definitions_than_are_kept_are_ambiguous_whatever_the_kept_ones_are() {
        let one = vec![definition(SymbolKind::Class)];
        assert_eq!(some(one.clone(), 1).status(), Status::Answered);
        assert_eq!(some(one, 51).status(), Status::Ambiguous);
        assert_eq!(
            Exact::None(Answer::found(String::new())).status(),
            Status::Missing
        );
    }
}
