//! A JavaScript or TypeScript module's default export, and the name an
//! import gives it: `Widget` of `import Widget from './widget'`. The
//! importing file uses that name, never the definition's own, so a
//! review lists the import as a rename rather than the definition as
//! used nowhere. The import is told by its module's last word (`widget`
//! of `'./widget'`, `cart` of `'./cart/index'`), which the review then
//! searches for beside the definitions' names.

use super::uses::is_word_char;

const EXPORT_DEFAULT: &str = "export default";
/// What may stand between `export default` and the name.
const DECLARES: &[&str] = &["async", "function", "class"];
const GENERATOR: char = '*';
const IMPORT: &str = "import";
const TYPE_ONLY: &str = "type";
const FROM: &str = "from";
/// The file a folder is imported as.
const INDEX: &str = "index";
const QUOTES: &[char] = &['\'', '"', '`'];

/// An import of a module's default export: the name it gives and the
/// last word of the module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultImport {
    pub line: usize,
    pub name: String,
    pub module: String,
}

/// Whether `text` exports `name` as its default: `export default function
/// name`, `export default class name`, or `export default name;` after
/// its declaration.
pub fn is_default_export(text: &str, name: &str) -> bool {
    text.match_indices(EXPORT_DEFAULT).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let mut rest = &text[at + EXPORT_DEFAULT.len()..];
        if before.is_some_and(is_word_char) || !rest.starts_with(char::is_whitespace) {
            return false;
        }
        while let Some(after) = DECLARES
            .iter()
            .find_map(|word| word_after(rest.trim_start(), word))
        {
            rest = after.trim_start_matches(GENERATOR);
        }
        word_after(rest.trim_start(), name).is_some()
    })
}

/// The word a module is imported by: its file's name without the
/// extension, or its folder's name for an `index` file. Of a path in the
/// repository and of an import's module alike.
pub fn module_word(path: &str) -> &str {
    let mut parts = path.trim_end_matches('/').rsplit('/');
    let name = parts.next().unwrap_or(path);
    let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
    match stem == INDEX {
        true => parts.next().unwrap_or(stem),
        false => stem,
    }
}

/// The default import of one import statement, on `line`: `Widget` and
/// `widget` of `import Widget, { other } from './widget'`.
pub fn default_import(statement: &str, line: usize) -> Option<DefaultImport> {
    let mut rest = word_after(statement.trim_start(), IMPORT)?.trim_start();
    if let Some(after) =
        word_after(rest, TYPE_ONLY).filter(|after| !after.trim_start().starts_with(FROM))
    {
        rest = after.trim_start();
    }
    let end = rest.find(|c| !is_word_char(c)).unwrap_or(rest.len());
    let (name, after) = rest.split_at(end);
    let after = after.trim_start();
    if name.is_empty() || !(after.starts_with(',') || word_after(after, FROM).is_some()) {
        return None;
    }
    let quoted = statement.rsplit(QUOTES).nth(1)?;
    Some(DefaultImport {
        line,
        name: name.to_owned(),
        module: module_word(quoted).to_owned(),
    })
}

/// What follows `word` at the start of `text`, when it stands there whole.
fn word_after<'t>(text: &'t str, word: &str) -> Option<&'t str> {
    let rest = text.strip_prefix(word)?;
    (!rest.starts_with(is_word_char)).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_export_is_told_by_each_way_of_writing_it() {
        assert!(is_default_export(
            "export default function widget() {}",
            "widget"
        ));
        assert!(is_default_export(
            "export default async function* widget() {}",
            "widget"
        ));
        assert!(is_default_export(
            "export default class Widget {}",
            "Widget"
        ));
        assert!(is_default_export(
            "function widget() {}\nexport default widget;\n",
            "widget"
        ));
        assert!(!is_default_export("export function widget() {}", "widget"));
        assert!(!is_default_export(
            "export default function widgets() {}",
            "widget"
        ));
        assert!(!is_default_export(
            "export default function other() {}",
            "widget"
        ));
        assert!(
            !is_default_export("reexport default widget", "widget"),
            "not the keyword"
        );
        assert!(!is_default_export("export defaultwidget", "widget"));
    }

    #[test]
    fn a_module_is_named_by_its_file_or_its_folder_for_an_index() {
        assert_eq!(module_word("src/d1.ts"), "d1");
        assert_eq!(module_word("./d1"), "d1");
        assert_eq!(module_word("../ui/widget.js"), "widget");
        assert_eq!(module_word("src/cart/index.ts"), "cart");
        assert_eq!(module_word("./cart/index"), "cart");
        assert_eq!(module_word("./cart/"), "cart");
        assert_eq!(module_word("index.ts"), "index", "no folder to name it");
    }

    #[test]
    fn a_default_import_gives_its_name_and_module_and_any_other_none() {
        let import = |statement| default_import(statement, 3).map(|d| (d.name, d.module));
        let pair = |name: &str, module: &str| Some((name.to_owned(), module.to_owned()));
        assert_eq!(import("import Widget from './d1';"), pair("Widget", "d1"));
        assert_eq!(
            import("import W, { x } from \"./ui/widget\""),
            pair("W", "widget")
        );
        assert_eq!(
            import("import W, * as all from './cart/index'"),
            pair("W", "cart")
        );
        assert_eq!(
            import("import type Props from './props'"),
            pair("Props", "props")
        );
        assert_eq!(
            import("import type from './t'"),
            pair("type", "t"),
            "a default named type"
        );
        assert_eq!(import("import { Widget } from './d1'"), None, "named");
        assert_eq!(import("import * as all from './d1'"), None);
        assert_eq!(import("import './side-effect'"), None);
        assert_eq!(import("import os, sys"), None, "Python: no module string");
        assert_eq!(import("use crate::cart;"), None);
        assert_eq!(default_import("import W from './d1'", 3).unwrap().line, 3);
    }
}
