//! A query naming a declaration is stronger evidence than a mention in a
//! caller. Compare the whole query, keeping word order and digits. BM25
//! alone loses both the order and words such as "has" and "to".

use crate::chunk::{FILE_KIND, Span};

pub(super) struct Identifier<'a> {
    name: &'a str,
    owner: Option<&'a str>,
}

impl<'a> Identifier<'a> {
    pub(super) fn parse(query: &'a str) -> Option<Self> {
        let query = query.trim_matches('`');
        let query = query.strip_suffix("()").unwrap_or(query);
        let (owner, name) = match query.rsplit_once('.').or_else(|| query.rsplit_once("::")) {
            Some((owner, name)) if valid(owner) => (Some(owner), name),
            Some(_) => return None,
            None => (None, query),
        };
        valid(name).then_some(Self { name, owner })
    }

    pub(super) fn bonus(&self, span: &Span) -> f32 {
        if span.kind == FILE_KIND {
            return 0.0;
        }
        let (owner, name) = span.name.rsplit_once('.').unwrap_or(("", &span.name));
        if self.owner.is_some_and(|expected| !same(expected, owner)) {
            return 0.0;
        }
        // Enough to outweigh a short declaration's penalty and a caller
        // two standard deviations closer to the question. Preserve the
        // other signals for overloads and prefer exact spelling.
        if self.name == name {
            4.0
        } else if same(self.name, name) {
            3.5
        } else {
            0.0
        }
    }
}

fn valid(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_'))
}

// No allocation per candidate on the search path.
fn same(query: &str, name: &str) -> bool {
    fn letters(s: &str) -> impl Iterator<Item = u8> + '_ {
        s.bytes()
            .filter(|b| !matches!(b, b' ' | b'_'))
            .map(|b| b.to_ascii_lowercase())
    }
    letters(query).eq(letters(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualification_limits_the_bonus_to_the_right_method() {
        let span = Span {
            kind: "method".into(),
            name: "Cart.addItem2".into(),
            start_line: 1,
            end_line: 2,
        };
        let bonus = |q| Identifier::parse(q).map_or(0.0, |id| id.bonus(&span));
        for q in ["Cart.addItem2", "Cart::add_item2()", "add item 2"] {
            assert!(bonus(q) > 0.0, "{q}");
        }
        for q in [
            "Item.addItem2",
            "addItem",
            "item add 2",
            "where is addItem2 called",
            "2",
            "",
        ] {
            assert_eq!(bonus(q), 0.0, "{q}");
        }
    }
}
