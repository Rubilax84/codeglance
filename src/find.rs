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

/// The definitions in `symbols` (children included) whose name equals
/// `name`, or starts with it ignoring case.
pub fn matches(name: &str, path: &str, symbols: &[Symbol]) -> Vec<Definition> {
    let wanted = name.to_lowercase();
    let mut found = Vec::new();
    let mut visit = |symbol: &Symbol, parent: Option<&str>| {
        if symbol.name.to_lowercase().starts_with(&wanted) {
            found.push(Definition::of(path, symbol, parent));
        }
    };
    for symbol in symbols {
        visit(symbol, None);
        for child in &symbol.children {
            visit(child, Some(&symbol.name));
        }
    }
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
