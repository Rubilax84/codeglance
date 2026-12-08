//! Which definitions answer a name, best first.

use crate::outline::{Symbol, SymbolKind};

/// At most this many definitions are listed.
pub const FIND_MAX: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub path: String,
    pub line: usize,
    /// The last line of its body.
    pub end_line: usize,
    pub kind: SymbolKind,
    pub name: String,
    pub parent: Option<String>,
    /// The line of the name, when the definition starts above it.
    pub name_line: Option<usize>,
}

impl Definition {
    /// `symbol` of the file `path`, a member of `parent` when it has one.
    pub fn of(path: &str, symbol: &Symbol, parent: Option<&str>) -> Definition {
        Definition {
            path: path.to_owned(),
            line: symbol.start_line,
            end_line: symbol.end_line,
            kind: symbol.kind,
            name: symbol.name.clone(),
            parent: parent.map(str::to_owned),
            name_line: symbol.name_line,
        }
    }
}

/// The definitions a grep for a declaration is after: named `name`, as one
/// of `kinds`; with `longer`, also those whose name starts with it, case
/// kept, as a pattern that ends at the name matches them.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    pub name: &'a str,
    pub kinds: &'a [SymbolKind],
    pub longer: bool,
}

impl Asked<'_> {
    pub fn takes(&self, definition: &Definition) -> bool {
        let named = match self.longer {
            true => definition.name.starts_with(self.name),
            false => definition.name == self.name,
        };
        named && self.kinds.contains(&definition.kind)
    }
}

/// The definitions in `symbols` (children at any depth included, each a
/// member of the one it is under) whose name equals `name`, or starts with
/// it ignoring case: a C# method sits under its class under a namespace.
pub fn matches(name: &str, path: &str, symbols: &[Symbol]) -> Vec<Definition> {
    fn visit(
        wanted: &str,
        path: &str,
        symbols: &[Symbol],
        parent: Option<&str>,
        found: &mut Vec<Definition>,
    ) {
        for symbol in symbols {
            if symbol.name.to_lowercase().starts_with(wanted) {
                found.push(Definition::of(path, symbol, parent));
            }
            visit(wanted, path, &symbol.children, Some(&symbol.name), found);
        }
    }
    let mut found = Vec::new();
    visit(&name.to_lowercase(), path, symbols, None, &mut found);
    found
}

/// Exact names first, then the prefix matches, each by path and line;
/// cut at `FIND_MAX`. Returns the kept ones and how many there were.
pub fn rank(name: &str, mut found: Vec<Definition>) -> (Vec<Definition>, usize) {
    found.sort_by(|a, b| (a.name != name, &a.path, a.line).cmp(&(b.name != name, &b.path, b.line)));
    let total = found.len();
    found.truncate(FIND_MAX);
    (found, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(kind: SymbolKind, name: &str, line: usize, children: Vec<Symbol>) -> Symbol {
        Symbol {
            kind,
            name: name.to_owned(),
            exported: false,
            decorator: None,
            start_line: line,
            end_line: line,
            name_line: None,
            children,
            fields: 0,
            deps: 0,
        }
    }

    #[test]
    fn a_member_is_found_at_any_depth_under_its_own_parent() {
        let total = symbol(SymbolKind::Method, "Total", 3, vec![]);
        let cart = symbol(SymbolKind::Class, "Cart", 2, vec![total]);
        let tally = symbol(SymbolKind::Function, "tally", 5, vec![]);
        let shop = symbol(SymbolKind::Module, "Shop", 1, vec![cart]);
        let found = matches("t", "a.cs", &[shop, tally]);
        let named: Vec<_> = found
            .iter()
            .map(|d| (d.name.as_str(), d.parent.as_deref()))
            .collect();
        assert_eq!(named, [("Total", Some("Cart")), ("tally", None)]);
        let cart = matches(
            "CART",
            "a.cs",
            &[symbol(
                SymbolKind::Module,
                "Shop",
                1,
                vec![symbol(SymbolKind::Class, "Cart", 2, vec![])],
            )],
        );
        assert_eq!(cart[0].parent.as_deref(), Some("Shop"));
    }
}
