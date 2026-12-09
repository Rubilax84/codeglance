//! What a type holds, from its outline alone: its fields, its methods and
//! the dependencies injected into it, with the methods of every `impl` of
//! it among its siblings (Rust spreads a type over several). Counted from
//! the symbols already parsed, never from the source again.

use super::{Symbol, SymbolKind};
use std::collections::HashMap;

/// The kinds a type is defined as; an `impl` only adds to one.
pub const TYPE_KINDS: &[SymbolKind] = &[SymbolKind::Struct, SymbolKind::Class, SymbolKind::Enum];
/// The kinds of a member that is a method.
pub const METHOD_KINDS: &[SymbolKind] = &[
    SymbolKind::Method,
    SymbolKind::Constructor,
    SymbolKind::Getter,
    SymbolKind::Setter,
];
/// Between a trait and the type in an `impl`'s name: `Display for Cart`.
const TRAIT_SEPARATOR: &str = " for ";

/// The members of one type, or of one `impl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Members {
    pub fields: usize,
    pub methods: usize,
    /// Injected dependencies, apart from the fields.
    pub injects: usize,
}

/// The methods among `symbol`'s children.
pub fn methods(symbol: &Symbol) -> usize {
    symbol
        .children
        .iter()
        .filter(|child| METHOD_KINDS.contains(&child.kind))
        .count()
}

/// `Cart` of `Display for Cart`: the type an `impl` adds to.
pub fn own_type(name: &str) -> &str {
    name.rsplit(TRAIT_SEPARATOR).next().unwrap_or(name)
}

/// `Display` of `Display for Cart`; `None` for an `impl` of the type's own.
pub fn trait_of(name: &str) -> Option<String> {
    name.rsplit_once(TRAIT_SEPARATOR)
        .map(|(of, _)| of.to_owned())
}

/// The members of each symbol of `siblings` that is a type or an `impl`,
/// by its place among them: a type's methods with those of every `impl`
/// of it there, an `impl`'s its own. Each list of siblings is gone over
/// twice, whatever the number of types in it.
pub fn of_siblings(siblings: &[Symbol]) -> HashMap<usize, Members> {
    let mut impl_methods: HashMap<&str, usize> = HashMap::new();
    for symbol in siblings.iter().filter(|s| s.kind == SymbolKind::Impl) {
        *impl_methods.entry(own_type(&symbol.name)).or_default() += methods(symbol);
    }
    siblings
        .iter()
        .enumerate()
        .filter_map(|(at, symbol)| {
            let members = match symbol.kind {
                SymbolKind::Impl => Members {
                    methods: methods(symbol),
                    ..Members::default()
                },
                kind if TYPE_KINDS.contains(&kind) => Members {
                    fields: symbol.fields,
                    methods: methods(symbol)
                        + impl_methods.get(symbol.name.as_str()).copied().unwrap_or(0),
                    injects: symbol.deps,
                },
                _ => return None,
            };
            Some((at, members))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(kind: SymbolKind, name: &str, children: Vec<Symbol>) -> Symbol {
        Symbol {
            kind,
            name: name.into(),
            exported: false,
            decorator: None,
            start_line: 1,
            end_line: 2,
            name_line: None,
            children,
            fields: 0,
            deps: 0,
        }
    }

    fn method(name: &str) -> Symbol {
        symbol(SymbolKind::Method, name, Vec::new())
    }

    #[test]
    fn a_type_counts_the_methods_of_every_impl_of_it_among_its_siblings() {
        let mut cart = symbol(SymbolKind::Struct, "Cart", Vec::new());
        cart.fields = 3;
        let mut service = symbol(
            SymbolKind::Class,
            "Service",
            vec![
                symbol(SymbolKind::Constructor, "constructor", Vec::new()),
                method("a"),
                symbol(SymbolKind::Getter, "g", Vec::new()),
                symbol(SymbolKind::Setter, "s", Vec::new()),
                symbol(SymbolKind::Const, "c", Vec::new()),
            ],
        );
        service.fields = 2;
        service.deps = 4;
        let siblings = vec![
            cart,
            symbol(SymbolKind::Impl, "Cart", vec![method("a"), method("b")]),
            symbol(SymbolKind::Impl, "Display for Cart", vec![method("fmt")]),
            symbol(SymbolKind::Impl, "Other", vec![method("x")]),
            symbol(SymbolKind::Function, "free", Vec::new()),
            service,
            symbol(SymbolKind::Enum, "Kind", Vec::new()),
        ];
        let members = of_siblings(&siblings);
        let of = |fields, methods, injects| Members {
            fields,
            methods,
            injects,
        };
        assert_eq!(members[&0], of(3, 3, 0));
        assert_eq!(members[&1], of(0, 2, 0));
        assert_eq!(members[&2], of(0, 1, 0));
        assert_eq!(members[&3], of(0, 1, 0));
        assert!(!members.contains_key(&4));
        assert_eq!(members[&5], of(2, 4, 4));
        assert_eq!(members[&6], of(0, 0, 0));
    }

    #[test]
    fn an_impl_names_its_type_and_its_trait() {
        assert_eq!(own_type("Display for Cart"), "Cart");
        assert_eq!(own_type("Cart"), "Cart");
        assert_eq!(trait_of("Display for Cart").as_deref(), Some("Display"));
        assert_eq!(trait_of("Cart"), None);
    }
}
