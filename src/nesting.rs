//! How deep codeglance follows anything nested in what it reads - groups in
//! a grep pattern, symbols in a file, the nodes of a syntax tree. Each level
//! is a frame on the stack, so past a limit the reading goes no deeper: a
//! file nested ten thousand deep would otherwise end the process, the
//! server and the hook with it.

/// The most groups, or symbols, followed one inside another.
pub const MOST_NESTED: usize = 32;
/// The most nodes of a syntax tree followed one inside another: a symbol
/// is many nodes deep, and real code a few dozen symbols at most.
pub const MOST_SYNTAX_NESTED: usize = 1024;

/// How deep a walk has gone, which says whether it may go one level more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Depth {
    level: usize,
    most: usize,
}

impl Depth {
    /// The top of a walk of symbols or groups.
    pub fn top() -> Depth {
        Depth::within(MOST_NESTED)
    }

    /// The top of a walk that goes `most` levels in.
    pub fn within(most: usize) -> Depth {
        Depth { level: 0, most }
    }

    /// One level further in; `None` past the limit, where what is nested
    /// deeper is left out.
    pub fn deeper(self) -> Option<Depth> {
        (self.level < self.most).then_some(Depth {
            level: self.level + 1,
            ..self
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(mut depth: Depth) -> usize {
        let mut levels = 0;
        while let Some(deeper) = depth.deeper() {
            depth = deeper;
            levels += 1;
        }
        levels
    }

    #[test]
    fn a_walk_goes_its_limit_in_and_no_further() {
        assert_eq!(levels(Depth::top()), MOST_NESTED);
        assert_eq!(levels(Depth::within(3)), 3);
    }
}
