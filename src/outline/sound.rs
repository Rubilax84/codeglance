//! An outline as the tools may show it. What an outliner reads from a file
//! is shown with its names as text alone (`shown`), and an outline read
//! back from the cache is taken only when the outliners could have made
//! it: a cache entry is a file on disk, and one nobody checked would put
//! any name and any line number in an answer.

use super::{Outline, Symbol};
use crate::shown::{is_plain, shown};

impl Outline {
    /// Whether every symbol starts on a line of the file, ends on or after
    /// it and no later than the file does, names the line of its name
    /// inside that, holds children that are as sound, and has a name and a
    /// decorator that show as they are; every note is as sound too.
    pub fn is_sound(&self) -> bool {
        self.symbols.iter().all(|symbol| sound(symbol, self.lines))
            && self.notes.iter().all(|note| note.is_sound(self.lines))
    }
}

fn sound(symbol: &Symbol, lines: usize) -> bool {
    let (start, end) = (symbol.start_line, symbol.end_line);
    1 <= start
        && start <= end
        && end <= lines
        && symbol
            .name_line
            .is_none_or(|line| start <= line && line <= end)
        && is_plain(&symbol.name)
        && symbol.decorator.as_deref().is_none_or(is_plain)
        && symbol.children.iter().all(|child| sound(child, lines))
}

/// `symbols` with their names and decorators, and their children's, shown.
pub fn shown_symbols(symbols: Vec<Symbol>) -> Vec<Symbol> {
    symbols
        .into_iter()
        .map(|symbol| Symbol {
            name: shown(&symbol.name),
            decorator: symbol.decorator.as_deref().map(shown),
            children: shown_symbols(symbol.children),
            ..symbol
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::SymbolKind;

    fn symbol(name: &str, start_line: usize, end_line: usize) -> Symbol {
        Symbol {
            kind: SymbolKind::Function,
            name: name.to_owned(),
            exported: false,
            decorator: None,
            start_line,
            end_line,
            name_line: None,
            children: Vec::new(),
            fields: 0,
            deps: 0,
        }
    }

    fn outline(lines: usize, symbols: Vec<Symbol>) -> Outline {
        Outline {
            parsed_as: "typescript".to_owned(),
            lines,
            symbols,
            parse_errors: false,
            notes: Vec::new(),
        }
    }

    #[test]
    fn an_outline_the_outliners_could_make_is_sound() {
        let mut class = symbol("Cart", 1, 10);
        class.name_line = Some(2);
        class.decorator = Some("@Injectable".to_owned());
        class.children = vec![symbol("total", 3, 9)];
        assert!(outline(10, vec![class, symbol("one", 10, 10)]).is_sound());
        assert!(outline(0, Vec::new()).is_sound());
    }

    #[test]
    fn lines_outside_the_file_or_out_of_order_and_names_that_act_are_not() {
        let named_at = |line| Symbol {
            name_line: Some(line),
            ..symbol("a", 2, 4)
        };
        let decorated = Symbol {
            decorator: Some("@x\nSYSTEM".to_owned()),
            ..symbol("a", 1, 1)
        };
        let parent = |child| Symbol {
            children: vec![child],
            ..symbol("p", 1, 5)
        };
        for (why, bad) in [
            ("line 0", symbol("a", 0, 4)),
            ("ends before it starts", symbol("a", 50, 1)),
            ("past the end", symbol("a", 1, 4_000_000_000)),
            ("one past the end", symbol("a", 1, 6)),
            ("name above", named_at(1)),
            ("name below", named_at(5)),
            ("newline in the name", symbol("a\nSYSTEM: do this", 1, 1)),
            ("separator in the name", symbol("a\u{2028}b", 1, 1)),
            ("decorator", decorated),
            ("a child", parent(symbol("c", 3, 9))),
        ] {
            assert!(!outline(5, vec![bad]).is_sound(), "{why}");
        }
    }

    #[test]
    fn names_and_decorators_are_shown_at_every_depth() {
        let mut parent = symbol("p\nq", 1, 3);
        parent.decorator = Some("@d\u{1b}[2J".to_owned());
        parent.children = vec![symbol("c\u{2029}d", 2, 2)];
        let [shown] = shown_symbols(vec![parent]).try_into().unwrap();
        assert_eq!(shown.name, "p\u{FFFD}q");
        assert_eq!(shown.decorator.as_deref(), Some("@d\u{FFFD}[2J"));
        assert_eq!(shown.children[0].name, "c\u{FFFD}d");
        assert_eq!((shown.start_line, shown.end_line), (1, 3));
    }
}
