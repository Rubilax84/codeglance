//! The C# outliner, read with the grammar crate linked into the tests only
//! (the binary loads it at run time), and the lazy loading of a grammar
//! through `outline::Loaded`.

mod support;

use codeglance::cache::MemoryCache;
use codeglance::grammar::{Grammars, Unavailable, Why};
use codeglance::outline::{
    CSharp, Go, Java, JavaScript, Loaded, Markdown, Outliner, Outliners, Python, Rust, Sfc, Tsx,
    TypeScript,
};
use codeglance::outlines::Outlines;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use support::{TempRepo, flat_outline};
use tree_sitter::Language;

/// A grammar there or not, counting how often it was asked for.
struct Fixed {
    grammar: Option<Language>,
    loads: AtomicUsize,
}

impl Fixed {
    fn with(grammar: Option<Language>) -> Arc<Fixed> {
        Arc::new(Fixed {
            grammar,
            loads: AtomicUsize::new(0),
        })
    }

    fn loads(&self) -> usize {
        self.loads.load(Ordering::SeqCst)
    }
}

impl Grammars for Fixed {
    fn claims(&self, language: &str, extension: &str) -> bool {
        language == "csharp" && extension == "cs"
    }
    fn load(&self, language: &str) -> Result<Language, Unavailable> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        self.grammar.clone().ok_or(Unavailable {
            name: "C#".into(),
            language: language.into(),
            why: Why::NotInstalled,
        })
    }
}

fn csharp() -> Loaded<CSharp> {
    Loaded::new(CSharp, Fixed::with(Some(grammar())))
}

fn grammar() -> Language {
    Language::new(tree_sitter_c_sharp::LANGUAGE)
}

const SHOP: &str = "\
using System;

namespace Shop.Orders
{
    [Serializable]
    [Table(\"carts\"), Audited]
    public class Cart : Base, IPriced
    {
        public const int Limit = 10, Max = 20;
        private static readonly string Name = \"x\";
        internal static int shared;
        private int count;
        private readonly List<Item> items, more;
        [Inject] private IClock clock;

        public Cart(IRepo repo, ILogger<Cart> log, string name, int n, List<Item> seed) {}
        Cart() {}

        [HttpGet(\"total\")]
        public int Total() { return 0; }

        public string Label { get; set; }
        internal static T Pick<T>(T a) => a;

        public enum Color { Red, Green }

        private struct Point { public int X; public int Y; }
    }

    internal interface IPriced
    {
        int Price();
        string Code { get; }
        private void Hidden() {}
    }

    public record Money(decimal Amount, string Currency);
    public record struct Range(int From, int To);
    public delegate void Changed(object sender);

    namespace Inner
    {
        class Deep {}
    }
}
";

const CONTROLLER: &str = "\
namespace Shop.Api;

using System;

[ApiController]
public sealed class OrdersController(IOrders orders, ILogger<OrdersController> log, string name)
    : ControllerBase
{
    [HttpGet]
    public IActionResult Get() => Ok();
}

public interface IOrders { }
";

#[test]
fn every_kind_under_its_namespace_with_visibility_and_attributes() {
    assert_eq!(
        flat_outline(&csharp(), SHOP),
        [
            "mod Shop.Orders 3-45",
            "  export [Serializable] [Table] [Audited] class Cart 5-28 (name at 7)",
            "    export const Limit 9-9",
            "    export const Max 9-9",
            "    const Name 10-10",
            "    export constructor Cart 16-16",
            "    constructor Cart 17-17",
            "    export [HttpGet] method Total 19-20 (name at 20)",
            "    export method Label 22-22",
            "    method Pick 23-23",
            "    export enum Color 25-25",
            "    struct Point 27-27",
            "  interface IPriced 30-35",
            "    export method Price 32-32",
            "    export method Code 33-33",
            "    method Hidden 34-34",
            "  export class Money 37-37",
            "  export struct Range 38-38",
            "  export type Changed 39-39",
            "  mod Inner 41-44",
            "    class Deep 43-43",
        ]
    );
}

#[test]
fn a_file_scoped_namespace_holds_the_types_after_it() {
    assert_eq!(
        flat_outline(&csharp(), CONTROLLER),
        [
            "mod Shop.Api 1-13",
            "  export [ApiController] class OrdersController 5-11 (name at 6)",
            "    export [HttpGet] method Get 9-10 (name at 10)",
            "  export interface IOrders 13-13",
        ]
    );
}

#[test]
fn types_outside_a_namespace_stay_at_the_top() {
    let source = "class A {}\nnamespace N { class B {} }\nstruct C {}\n";
    assert_eq!(
        flat_outline(&csharp(), source),
        ["class A 1-1", "mod N 2-2", "  class B 2-2", "struct C 3-3"]
    );
}

#[test]
fn counts_fields_and_dependencies_of_a_type() {
    let symbols = csharp().outline(SHOP).unwrap();
    let mut counts = Vec::new();
    fn walk<'s>(
        symbols: &'s [codeglance::outline::Symbol],
        out: &mut Vec<(&'s str, usize, usize)>,
    ) {
        for s in symbols {
            if s.fields + s.deps > 0 {
                out.push((s.name.as_str(), s.fields, s.deps));
            }
            walk(&s.children, out);
        }
    }
    walk(&symbols, &mut counts);
    // Cart: `shared`, `count`, `items`, `more`; `clock` is injected, and
    // the widest constructor takes an IRepo and an ILogger (not string,
    // int or List). Point: X and Y. A record's parameters are its fields.
    assert_eq!(
        counts,
        [
            ("Cart", 4, 3),
            ("Point", 2, 0),
            ("Money", 2, 0),
            ("Range", 2, 0)
        ]
    );
    let primary = csharp().outline(CONTROLLER).unwrap();
    let controller = &primary[0].children[0];
    assert_eq!(
        (controller.fields, controller.deps),
        (0, 2),
        "a primary constructor's"
    );
}

#[test]
fn only_const_and_static_readonly_fields_are_constants() {
    let source = "\
class A {
    static int shared;
    readonly int fixed_ = 1;
    static readonly int One = 1;
    const int Two = 2;
}
";
    assert_eq!(
        flat_outline(&csharp(), source),
        ["class A 1-6", "  const One 4-4", "  const Two 5-5"]
    );
    assert_eq!(csharp().outline(source).unwrap()[0].fields, 2);
}

#[test]
fn public_is_exported_and_internal_or_none_is_not() {
    let source = "\
public class A {}
internal class B {}
class C {
    public void Open() {}
    internal void Shared() {}
    protected void Kin() {}
    void Own() {}
}
";
    assert_eq!(
        flat_outline(&csharp(), source),
        [
            "export class A 1-1",
            "class B 2-2",
            "class C 3-8",
            "  export method Open 4-4",
            "  method Shared 5-5",
            "  method Kin 6-6",
            "  method Own 7-7",
        ]
    );
}

#[test]
fn a_file_without_types_and_a_syntax_error() {
    assert!(flat_outline(&csharp(), "using System;\n").is_empty());
    let symbols = flat_outline(&csharp(), "class Good {}\nclass Broken { void F( {\n");
    assert_eq!(symbols.first().map(String::as_str), Some("class Good 1-1"));
    assert!(csharp().outline("}}} class (").is_ok());
}

#[test]
fn cs_is_outlined_only_once_its_grammar_loaded() {
    let there = csharp();
    assert_eq!(there.language(), "csharp");
    assert!(there.supports("src/Cart.cs") && there.supports("Cart.CS"));
    assert!(!there.supports("Cart.css") && !there.supports("Cart.java"));
    assert!(there.grammar().is_some());
    assert_eq!(there.missing("Cart.cs"), None);
    let absent = Loaded::new(CSharp, Fixed::with(None));
    assert!(!absent.supports("Cart.cs"));
    assert!(absent.grammar().is_none());
    assert_eq!(
        absent.missing("Cart.cs").as_deref(),
        Some("C# is not installed: codeglance grammar add csharp")
    );
    assert_eq!(absent.missing("Cart.java"), None);
    let error = absent.outline("class A {}").unwrap_err().to_string();
    assert!(error.contains("not installed"), "{error}");
}

#[test]
fn other_files_never_ask_for_the_grammar() {
    let grammars = Fixed::with(Some(grammar()));
    let outliners = Outliners::new(vec![
        Box::new(TypeScript),
        Box::new(Tsx),
        Box::new(JavaScript),
        Box::new(Rust),
        Box::new(Python),
        Box::new(Go),
        Box::new(Java),
        Box::new(Sfc::vue()),
        Box::new(Markdown),
        Box::new(Loaded::new(CSharp, grammars.clone())),
    ]);
    let repo = TempRepo::new();
    let paths = [
        "a.ts", "b.tsx", "c.js", "d.rs", "e.py", "f.go", "G.java", "h.md", "i.txt", "j.vue",
    ];
    for path in paths {
        repo.write(path, "x\n");
    }
    repo.commit();
    let outlines = Outlines::new(Box::<MemoryCache>::default(), outliners);
    for path in paths {
        outlines.of(&repo.scan(), path).unwrap();
        assert!(outlines.missing(path).is_none());
        assert!(!outlines.defines("k.css"));
    }
    assert_eq!(
        grammars.loads(),
        0,
        "no file of another language loads the grammar"
    );
    repo.write("Cart.cs", "class Cart {}\n").commit();
    let outline = outlines.of(&repo.scan(), "Cart.cs").unwrap();
    assert_eq!(outline.parsed_as, "csharp");
    assert_eq!(outline.symbols[0].name, "Cart");
    assert!(grammars.loads() > 0);
}

/// Nesting far past `MOST_NESTED` is outlined down to it, and the walk
/// never runs out of stack.
#[test]
fn nesting_past_the_limit_is_outlined_down_to_it() {
    use codeglance::nesting::MOST_NESTED;
    let levels = |n: usize| {
        support::depth(
            &csharp()
                .outline(&support::nested("namespace A { ", "}", n))
                .unwrap(),
        )
    };
    assert_eq!(
        levels(MOST_NESTED + 1),
        MOST_NESTED + 1,
        "all of it, up to the limit"
    );
    assert_eq!(levels(support::FAR_TOO_DEEP), MOST_NESTED + 1);
}

#[test]
fn types_nested_past_the_limit_are_outlined_down_to_it() {
    use codeglance::nesting::MOST_NESTED;
    let levels = |n: usize| {
        support::depth(
            &csharp()
                .outline(&support::nested("class A { ", "}", n))
                .unwrap(),
        )
    };
    assert_eq!(levels(MOST_NESTED + 1), MOST_NESTED + 1);
    assert_eq!(levels(support::FAR_TOO_DEEP), MOST_NESTED + 1);
}
