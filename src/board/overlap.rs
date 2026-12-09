//! Whether a claim meets a change: a claim of a whole file meets any change
//! of it, and a folder's any change under it; a claim of a symbol meets a change whose lines cross the lines
//! the symbol stands at now, asked of the outline when the change is
//! judged, not when it was claimed (the symbol may have moved since). A
//! symbol that is found no more meets the whole file: better a word too
//! many than a change in someone's function let through.

use super::item::Item;
use crate::diff::Lines;

/// Where the symbols of a file stand now.
pub trait Symbols {
    /// The lines of each definition of `symbol` in `path`; none when it
    /// is not found.
    fn lines_of(&self, path: &str, symbol: &str) -> Vec<Lines>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlap {
    Apart,
    Meets,
    /// The symbol is not found now, so the claim is taken as the file's.
    NotFound,
}

impl Overlap {
    pub fn meets(self) -> bool {
        self != Overlap::Apart
    }
}

/// Whether the claim of `claimed` meets the `changed` lines of `path`.
pub fn overlap(claimed: &str, path: &str, changed: &[Lines], symbols: &dyn Symbols) -> Overlap {
    let item = Item::of(claimed);
    if !item.covers(path) || changed.is_empty() {
        return Overlap::Apart;
    }
    let Some(symbol) = item.symbol else {
        return Overlap::Meets;
    };
    let now = symbols.lines_of(path, symbol);
    if now.is_empty() {
        return Overlap::NotFound;
    }
    let crossed = now.iter().any(|stands| {
        changed
            .iter()
            .any(|change| stands.overlaps(change.start, change.end))
    });
    match crossed {
        true => Overlap::Meets,
        false => Overlap::Apart,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Cart.total` at lines 10-20 and, after a move, wherever told.
    struct At(Vec<Lines>);

    impl Symbols for At {
        fn lines_of(&self, _path: &str, symbol: &str) -> Vec<Lines> {
            match symbol {
                "Cart.total" => self.0.clone(),
                _ => Vec::new(),
            }
        }
    }

    fn lines(start: usize, end: usize) -> Lines {
        Lines { start, end }
    }

    fn at(start: usize, end: usize) -> At {
        At(vec![lines(start, end)])
    }

    #[test]
    fn a_whole_file_claim_meets_any_change_of_that_file_only() {
        let symbols = at(10, 20);
        let change = [lines(1, 1)];
        assert_eq!(overlap("a.ts", "a.ts", &change, &symbols), Overlap::Meets);
        assert_eq!(overlap("a.ts", "b.ts", &change, &symbols), Overlap::Apart);
        assert_eq!(
            overlap("a.ts", "a.ts", &[], &symbols),
            Overlap::Apart,
            "no change"
        );
        assert_eq!(
            overlap("task #12", "task ", &change, &symbols),
            Overlap::Apart,
            "a task is no file"
        );
        assert_eq!(
            overlap("src/", "src/a.ts", &change, &symbols),
            Overlap::Meets
        );
        assert_eq!(
            overlap("src/", "lib/a.ts", &change, &symbols),
            Overlap::Apart
        );
        assert_eq!(overlap("src/", "src/a.ts", &[], &symbols), Overlap::Apart);
    }

    #[test]
    fn a_symbol_claim_meets_a_change_crossing_its_lines_now() {
        let symbols = at(10, 20);
        let meets = |start, end| overlap("a.ts#Cart.total", "a.ts", &[lines(start, end)], &symbols);
        assert_eq!(meets(15, 15), Overlap::Meets);
        assert_eq!(meets(5, 10), Overlap::Meets, "its first line");
        assert_eq!(meets(20, 30), Overlap::Meets, "its last line");
        assert_eq!(meets(1, 9), Overlap::Apart);
        assert_eq!(meets(21, 21), Overlap::Apart);
        assert_eq!(
            overlap(
                "a.ts#Cart.total",
                "a.ts",
                &[lines(1, 2), lines(12, 12)],
                &symbols
            ),
            Overlap::Meets,
            "any of the changes"
        );
        assert_eq!(
            overlap("a.ts#Cart.total", "a.ts", &[Lines::WHOLE], &symbols),
            Overlap::Meets,
            "a file written whole"
        );
    }

    #[test]
    fn a_moved_symbol_is_found_where_it_is_now_and_a_vanished_one_is_the_file() {
        let moved = at(40, 50);
        let change = |start, end| [lines(start, end)];
        assert_eq!(
            overlap("a.ts#Cart.total", "a.ts", &change(15, 15), &moved),
            Overlap::Apart
        );
        assert_eq!(
            overlap("a.ts#Cart.total", "a.ts", &change(45, 45), &moved),
            Overlap::Meets
        );
        let both = At(vec![lines(1, 3), lines(40, 50)]);
        assert_eq!(
            overlap("a.ts#Cart.total", "a.ts", &change(2, 2), &both),
            Overlap::Meets,
            "any of its definitions"
        );
        let gone = overlap("a.ts#Cart.gone", "a.ts", &change(1, 1), &moved);
        assert_eq!(gone, Overlap::NotFound);
        assert!(gone.meets() && Overlap::Meets.meets() && !Overlap::Apart.meets());
    }
}
