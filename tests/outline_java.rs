mod support;

use codeglance::outline::{Java, Outliner, Outliners};
use support::flat_outline;

const SHOP: &str = "\
package shop;

import java.util.List;

@Entity
@Table(name = \"carts\")
public class Cart<T> extends Base implements Priced {
    public static final int LIMIT = 10, MAX = 20;
    private static final String NAME = \"x\";
    private int count;
    List<T> items, more;

    public Cart(Repo repo, String name, int n) {}

    @Override
    public int total() { return 0; }

    static <K> K pick(K a) { return a; }

    public enum Color { RED, GREEN; int code() { return 1; } }

    record Point(int x, int y) {
        int sum() { return x + y; }
    }
}

interface Priced {
    int LIMIT = 3;
    int price();
    default int doubled() { return price() * 2; }
    private void hidden() {}
}

public @interface Marker {
    String value() default \"\";
}
";

#[test]
fn supports_java_extension_and_code_outliners() {
    assert_eq!(Java.language(), "java");
    assert!(Java.supports("src/Cart.java"));
    assert!(Java.supports("Cart.JAVA"));
    assert!(!Java.supports("Cart.kt"));
    assert!(Outliners::code().for_path("Cart.java").is_some());
    assert!(Java.grammar().is_some());
}

#[test]
fn every_kind_with_parents_visibility_and_annotations() {
    assert_eq!(
        flat_outline(&Java, SHOP),
        [
            "export @Entity @Table class Cart 5-25 (name at 7)",
            "  export const LIMIT 8-8",
            "  export const MAX 8-8",
            "  const NAME 9-9",
            "  export constructor Cart 13-13",
            "  export @Override method total 15-16 (name at 16)",
            "  method pick 18-18",
            "  export enum Color 20-20",
            "    method code 20-20",
            "  class Point 22-24",
            "    method sum 23-23",
            "interface Priced 27-32",
            "  export const LIMIT 28-28",
            "  export method price 29-29",
            "  export method doubled 30-30",
            "  method hidden 31-31",
            "export interface Marker 34-36",
            "  export method value 35-35",
        ]
    );
}

#[test]
fn counts_fields_and_dependencies_of_a_type() {
    let symbols = Java.outline(SHOP).unwrap();
    let counts: Vec<_> = symbols
        .iter()
        .flat_map(|s| std::iter::once(s).chain(&s.children))
        .filter(|s| s.fields + s.deps > 0)
        .map(|s| (s.name.as_str(), s.fields, s.deps))
        .collect();
    // Cart: `count`, `items`, `more`; a Repo is injected, String and int are not.
    assert_eq!(counts, [("Cart", 3, 1), ("Point", 2, 0)]);
}

#[test]
fn injected_fields_are_dependencies_and_the_widest_constructor_counts() {
    let source = "\
class A {
    @Autowired private Repo repo;
    @Inject Mailer mailer;
    private int n;
    A(Repo r, Mailer m, java.util.Optional<X> x, pkg.Clock c, Cache<User> u) {}
    A() {}
}
";
    let symbols = Java.outline(source).unwrap();
    // two injected fields, and the widest constructor: Repo, Mailer, Clock, Cache.
    assert_eq!((symbols[0].fields, symbols[0].deps), (1, 6));
}

#[test]
fn only_static_final_fields_are_constants() {
    let source = "\
class A {
    static int shared;
    final int fixed = 1;
    static final int ONE = 1;
}
";
    let symbols = Java.outline(source).unwrap();
    assert_eq!(
        flat_outline(&Java, source),
        ["class A 1-5", "  const ONE 4-4"]
    );
    assert_eq!(symbols[0].fields, 2);
}

#[test]
fn a_member_after_a_multi_line_annotation_names_its_own_line() {
    let source = "\
class A {
    @Deprecated(
        since = \"1\")
    void old() {}
}
";
    assert_eq!(
        flat_outline(&Java, source),
        ["class A 1-5", "  @Deprecated method old 2-4 (name at 4)"]
    );
}

#[test]
fn a_file_without_types_and_a_syntax_error() {
    assert!(flat_outline(&Java, "package p;\n").is_empty());
    let symbols = flat_outline(&Java, "class Good {}\nclass Broken { void f( {\n");
    assert_eq!(symbols.first().map(String::as_str), Some("class Good 1-1"));
    assert!(Java.outline("}}} class (").is_ok());
}

/// Nesting far past `MOST_NESTED` is outlined down to it, and the walk
/// never runs out of stack.
#[test]
fn nesting_past_the_limit_is_outlined_down_to_it() {
    use codeglance::nesting::MOST_NESTED;
    let levels = |n: usize| {
        support::depth(
            &Java
                .outline(&support::nested("class A { ", "}", n))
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
