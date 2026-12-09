//! The local name an import gives a definition: `h` of Python's `from shop
//! import helper as h`, of TypeScript's `import { helper as h }` and of
//! Rust's `use shop::helper as h;`. The file then uses `h`, never the
//! definition's name, so a review that finds no use says where it was
//! renamed rather than that it is used nowhere.

use super::uses::is_word_char;

/// The keyword that renames an import in Python, TypeScript and Rust.
const RENAMES: &str = "as";

/// The name `after` gives what stands right before it, when it starts
/// with `as` and a name: `h` of ` as h, other`.
pub fn renamed(after: &str) -> Option<&str> {
    let rest = after.trim_start().strip_prefix(RENAMES)?;
    let name = rest.trim_start();
    if name.len() == rest.len() {
        return None;
    }
    let end = name
        .char_indices()
        .find(|(_, c)| !is_word_char(*c))
        .map_or(name.len(), |(at, _)| at);
    (end > 0).then(|| &name[..end])
}

#[cfg(test)]
mod tests {
    use super::renamed;

    #[test]
    fn an_import_renamed_with_as_gives_the_new_name_and_any_other_none() {
        assert_eq!(renamed(" as h\n"), Some("h"));
        assert_eq!(renamed(" as sum }"), Some("sum"));
        assert_eq!(renamed("\n    as $total,"), Some("$total"));
        assert_eq!(renamed(" as h;"), Some("h"));
        assert_eq!(renamed(", other"), None, "not renamed");
        assert_eq!(renamed(" assert"), None, "a word that starts with as");
        assert_eq!(renamed(" as ,"), None, "no name after it");
        assert_eq!(renamed(""), None);
    }
}
