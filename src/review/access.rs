//! How a name is reached where it stands, read from the text right before
//! it: `Cart::total` and `Self::total` through a path, `cart.total` and
//! `this.total` on a value, `total` alone.

/// A path's step, `Cart::total`.
const PATH_STEP: &str = "::";
/// A member of a value, `cart.total`.
const MEMBER_STEP: char = '.';
/// What may stand between a value and its `.`: `a?.b`, `a!.b`, `a?.b()`.
const BEFORE_MEMBER: &[char] = &['?', '!'];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    Bare,
    /// After `::`, with the word before it: `Cart` of `Cart::total`.
    Path(Option<String>),
    /// After `.`, with the word before it when there is one: `cart` of
    /// `cart.total`, none of `cart().total`.
    Member(Option<String>),
}

impl Access {
    /// The word it is reached through, `Cart` of `Cart::new` or of `Cart.of`.
    pub fn qualifier(&self) -> Option<&str> {
        match self {
            Access::Bare => None,
            Access::Path(word) | Access::Member(word) => word.as_deref(),
        }
    }
}

/// How the name that starts at byte `at` of `text` is reached. A range
/// `0..n` or a spread `...n` is no member.
pub fn access(text: &str, at: usize) -> Access {
    let before = text[..at].trim_end();
    if let Some(rest) = before.strip_suffix(PATH_STEP) {
        return Access::Path(last_word(rest));
    }
    match before.strip_suffix(MEMBER_STEP) {
        Some(rest) if !rest.ends_with(MEMBER_STEP) => {
            Access::Member(last_word(rest.trim_end_matches(BEFORE_MEMBER)))
        }
        _ => Access::Bare,
    }
}

/// The word `text` ends with, if it ends with one.
fn last_word(text: &str) -> Option<String> {
    let text = text.trim_end();
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '_' || *c == '$')
        .last()
        .map(|(at, _)| at)?;
    Some(text[start..].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Access {
        access(text, text.rfind("total").unwrap())
    }

    #[test]
    fn a_name_is_reached_through_a_path_a_value_or_bare() {
        let path = |w: &str| Access::Path(Some(w.into()));
        let member = |w: &str| Access::Member(Some(w.into()));
        assert_eq!(at("Cart::total()"), path("Cart"));
        assert_eq!(at("Self ::\n    total()"), path("Self"));
        assert_eq!(at("<T as Sum>::total()"), Access::Path(None));
        assert_eq!(at("cart.total()"), member("cart"));
        assert_eq!(at("this.total"), member("this"));
        assert_eq!(at("cart?.total"), member("cart"));
        assert_eq!(at("cart!.total"), member("cart"));
        assert_eq!(at("make().total"), Access::Member(None));
        assert_eq!(at("total()"), Access::Bare);
        assert_eq!(at("0..total"), Access::Bare, "a range");
        assert_eq!(at("[...total]"), Access::Bare, "a spread");
        assert_eq!(at("x = total"), Access::Bare);
    }
}
