//! The uses in a file no grammar reads, as they were found before
//! grammars: a name once a line, comment and import lines left out, each
//! reached by its bare name, and none known to be imported.

use super::access::Access;
use super::uses::{Spot, line_of};
use std::collections::BTreeSet;

/// What starts a Rust line that brings a name in rather than uses it.
const RUST_USES: &[&str] = &["use ", "mod "];

/// A file no grammar reads: a name once a line, comment and import lines
/// left out, reached by its bare name.
pub(super) fn spots<'t>(
    text: &str,
    starts: &[usize],
    spelled: &[(usize, &'t str)],
) -> Vec<Spot<'t>> {
    let mut seen: BTreeSet<(usize, &str)> = BTreeSet::new();
    spelled
        .iter()
        .filter(|(at, name)| {
            let line = line_of(starts, *at);
            let words = line_text(text, starts, line);
            !is_comment(words) && !is_import(words) && seen.insert((line, name))
        })
        .map(|&(at, name)| Spot {
            name,
            at,
            access: Access::Bare,
            imported: false,
            binds: false,
        })
        .collect()
}

/// The text of the 1-based `line`, without its newline.
fn line_text<'t>(text: &'t str, starts: &[usize], line: usize) -> &'t str {
    let end = starts.get(line).map_or(text.len(), |next| next - 1);
    &text[starts[line - 1]..end]
}

fn is_comment(line: &str) -> bool {
    let text = line.trim_start();
    text.starts_with("//") || text.starts_with("/*") || text.starts_with('*')
}

/// An import names what the file uses; the use is further down. An
/// import over several lines still counts its names, one per line.
fn is_import(line: &str) -> bool {
    let text = line.trim_start();
    text.starts_with("import ")
        || text.starts_with("import{")
        || (text.starts_with("export") && text.contains(" from "))
        || is_rust_use(text)
}

/// `use a::b;` or `mod cart;`, alone or after a `pub`, `pub(crate)`.
fn is_rust_use(text: &str) -> bool {
    let rest = match text.split_once(' ') {
        Some((visibility, rest)) if visibility.starts_with("pub") => rest,
        _ => text,
    };
    RUST_USES.iter().any(|keyword| rest.starts_with(keyword))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_line_is_one_that_starts_as_a_comment() {
        for comment in ["// save()", "  /* save */", "   * save"] {
            assert!(is_comment(comment), "{comment}");
        }
        assert!(!is_comment("save(); // trailing"));
    }

    #[test]
    fn an_import_or_a_re_export_on_one_line_is_no_use() {
        for import in [
            "import { save } from './save';",
            "  import{save} from './save';",
            "export { save } from './save';",
            "export * from './save';",
        ] {
            assert!(is_import(import), "{import}");
        }
        for code in [
            "important(save);",
            "export const save = () => from;",
            "export function save() {}",
        ] {
            assert!(!is_import(code), "{code}");
        }
    }

    #[test]
    fn a_rust_use_or_module_line_is_no_use() {
        for import in [
            "use crate::cart::save;",
            "  pub use cart::save;",
            "pub(crate) use cart::{save, load};",
            "mod save;",
            "pub mod save;",
            "pub(super) mod save {",
        ] {
            assert!(is_import(import), "{import}");
        }
        for code in [
            "use_save(x);",
            "reuse(save);",
            "pub fn used(save: Save) {}",
            "pub fn model() -> Save {",
            "modify(save);",
            "let save = 1;",
        ] {
            assert!(!is_import(code), "{code}");
        }
    }
}
