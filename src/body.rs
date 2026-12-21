//! The source of a definition, for an agent that would otherwise find it
//! and read its lines in a second call: asked for by its name, or as
//! `Class.method` when several classes have a method of that name.

use crate::find::Definition;

/// At most this many definitions of one name are shown.
pub const READ_MAX: usize = 3;
/// A definition past this many lines is cut, so three of them stay under
/// `render::MAX_LINES`.
pub const BODY_MAX_LINES: usize = 120;

/// What read_symbol was asked for: `name`, or `parent.name`.
#[derive(Debug, PartialEq, Eq)]
pub struct Wanted<'a> {
    pub parent: Option<&'a str>,
    pub name: &'a str,
}

impl<'a> Wanted<'a> {
    pub fn parse(asked: &'a str) -> Wanted<'a> {
        match asked.rsplit_once('.') {
            Some((parent, name)) if !parent.is_empty() && !name.is_empty() => Wanted {
                parent: Some(parent),
                name,
            },
            _ => Wanted {
                parent: None,
                name: asked,
            },
        }
    }

    /// Named exactly so, and in that class when one was given; a Rust
    /// `impl Display for Cart` is in `Cart` too.
    pub fn is(&self, definition: &Definition) -> bool {
        definition.name == self.name
            && match (self.parent, definition.parent.as_deref()) {
                (None, _) => true,
                (Some(wanted), Some(parent)) => {
                    parent == wanted || parent.ends_with(&format!(" for {wanted}"))
                }
                (Some(_), None) => false,
            }
    }
}

/// A definition and its first `BODY_MAX_LINES` lines.
pub struct Body {
    pub definition: Definition,
    pub lines: Vec<String>,
    /// How many lines of it were cut.
    pub more: usize,
}

impl Body {
    /// A short receipt for this declaration and the extent already shown.
    /// Include the unseen tail so changes there also invalidate the receipt.
    pub(crate) fn receipt(&self, source: &[u8], excerpt: bool) -> String {
        let d = &self.definition;
        let lines = source
            .split(|b| *b == b'\n')
            .skip(d.line.saturating_sub(1))
            .take(d.end_line.saturating_sub(d.line) + 1);
        let mut key = format!(
            "{:?}:{}:{}:{:?}:{:?}:{}:",
            d.path, d.line, d.end_line, d.parent, d.name, excerpt
        )
        .into_bytes();
        for line in lines {
            key.extend_from_slice(line);
            key.push(b'\n');
        }
        crate::hash::sha256(&key)[..20].to_owned()
    }

    /// `definition`'s lines of `source`; a file that has since grown
    /// shorter gives what is left of them.
    pub fn cut(definition: Definition, source: &[u8]) -> Body {
        let text = String::from_utf8_lossy(source);
        let span = (definition.end_line + 1).saturating_sub(definition.line);
        let all: Vec<&str> = text
            .lines()
            .skip(definition.line.saturating_sub(1))
            .take(span)
            .collect();
        let shown = all.len().min(BODY_MAX_LINES);
        Body {
            lines: all[..shown].iter().map(|line| line.to_string()).collect(),
            more: all.len() - shown,
            definition,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::SymbolKind;

    fn definition(name: &str, parent: Option<&str>, line: usize, end_line: usize) -> Definition {
        Definition {
            path: "a.ts".into(),
            line,
            end_line,
            kind: SymbolKind::Method,
            name: name.into(),
            parent: parent.map(str::to_owned),
            name_line: None,
        }
    }

    #[test]
    fn a_dotted_name_is_a_method_of_a_class_and_a_bare_or_broken_one_is_a_name() {
        let method = |parent, name| Wanted {
            parent: Some(parent),
            name,
        };
        assert_eq!(Wanted::parse("Cart.add"), method("Cart", "add"));
        assert_eq!(Wanted::parse("a.Cart.add"), method("a.Cart", "add"));
        for whole in ["add", ".add", "Cart."] {
            assert_eq!(
                Wanted::parse(whole),
                Wanted {
                    parent: None,
                    name: whole
                }
            );
        }
    }

    #[test]
    fn the_name_must_be_exact_and_the_class_too_when_one_is_given() {
        let add = definition("add", Some("Cart"), 1, 1);
        assert!(Wanted::parse("add").is(&add));
        assert!(Wanted::parse("Cart.add").is(&add));
        assert!(!Wanted::parse("Basket.add").is(&add));
        assert!(!Wanted::parse("ad").is(&add), "a prefix is not the name");
        assert!(!Wanted::parse("Add").is(&add), "nor another case");
        assert!(!Wanted::parse("Cart.add").is(&definition("add", None, 1, 1)));
    }

    #[test]
    fn a_method_of_a_trait_impl_is_in_its_type_and_in_the_impl() {
        let fmt = definition("fmt", Some("fmt::Display for Cart"), 1, 1);
        assert!(Wanted::parse("Cart.fmt").is(&fmt));
        assert!(Wanted::parse("fmt::Display for Cart.fmt").is(&fmt));
        assert!(!Wanted::parse("art.fmt").is(&fmt), "the whole type name");
        assert!(
            !Wanted::parse("Display.fmt").is(&fmt),
            "the trait is not the type"
        );
    }

    #[test]
    fn the_lines_are_the_definition_s_own_and_a_long_one_is_cut() {
        let source = b"zero\none\r\ntwo\nthree\n";
        let body = Body::cut(definition("x", None, 2, 3), source);
        assert_eq!(body.lines, ["one", "two"]);
        assert_eq!(body.more, 0);

        let shrunk = Body::cut(definition("x", None, 3, 9), source);
        assert_eq!(shrunk.lines, ["two", "three"], "what is left of it");
        assert_eq!(shrunk.more, 0);

        let long: String = (1..=BODY_MAX_LINES + 5).map(|n| format!("{n}\n")).collect();
        let body = Body::cut(
            definition("x", None, 1, BODY_MAX_LINES + 5),
            long.as_bytes(),
        );
        assert_eq!(body.lines.len(), BODY_MAX_LINES);
        assert_eq!(body.lines.last().unwrap(), &BODY_MAX_LINES.to_string());
        assert_eq!(body.more, 5);
    }
}
