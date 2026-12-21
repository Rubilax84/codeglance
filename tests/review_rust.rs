//! Which Rust files a review counts as importing a changed definition's
//! module: through a `use`, a path, `super::`, a parent's `pub use`, and
//! for a crate's root `crate::` inside it and the package's name outside.

mod support;

use support::review::{changed, uses_of};

const CART: &str = "pub fn total_price() -> u32 {\n    1\n}\n";
const CART_CHANGED: &str = "pub fn total_price() -> u32 {\n    2\n}\n";

fn shop(shop_mod: &str) -> String {
    let repo = changed(
        &[
            ("src/shop/cart.rs", CART),
            ("src/shop/mod.rs", shop_mod),
            (
                "src/main.rs",
                "mod shop;\nuse crate::shop::total_price;\nfn main() {\n    total_price();\n}\n",
            ),
            (
                "src/shop/till.rs",
                "pub fn sum() -> u32 {\n    super::total_price()\n}\n",
            ),
            (
                "src/shop/cart/price.rs",
                "pub fn p() -> u32 {\n    super::total_price()\n}\n",
            ),
            (
                "src/other.rs",
                "pub fn g() -> u32 {\n    total_price()\n}\n",
            ),
            (
                "src/slices.rs",
                "pub fn s(v: &[u32]) -> u32 {\n    if let [total_price, ..] = v {\n        \
                 return *total_price;\n    }\n    match v {\n        [.., total_price] => *total_price,\n        \
                 _ => 0,\n    }\n}\n",
            ),
        ],
        "src/shop/cart.rs",
        CART_CHANGED,
    );
    uses_of(&repo, "total_price")
}

#[test]
fn a_use_through_a_parent_s_pub_use_is_a_use() {
    assert_eq!(
        shop("mod cart;\npub use cart::total_price;\n"),
        "src/main.rs:4 src/shop/cart/price.rs:2 src/shop/till.rs:2 | src/other.rs:2 / tests - | -",
        "main.rs names shop, which passes cart on; till.rs is shop's child; price.rs cart's; \
         slices.rs binds a local of the name"
    );
}

#[test]
fn a_parent_that_does_not_pass_the_module_on_is_no_way_to_it() {
    assert_eq!(
        shop("mod cart;\nuse cart::total_price;\npub use other::thing;\n"),
        "src/shop/cart/price.rs:2 | src/main.rs:4 src/other.rs:2 src/shop/till.rs:2 / tests - | -",
        "a private use passes nothing on, and a pub use of another module neither"
    );
}

#[test]
fn a_crate_root_is_reached_by_crate_inside_and_by_the_package_s_name_outside() {
    let lib = |n: u32| format!("pub mod shop;\npub fn total() -> u32 {{\n    {n}\n}}\n");
    let repo = changed(
        &[
            ("Cargo.toml", "[package]\nname = \"shop-keeper\"\n"),
            ("src/lib.rs", &lib(1)),
            (
                "src/shop.rs",
                "use crate::total;\npub fn f() -> u32 {\n    total()\n}\n",
            ),
            (
                "src/shop/till.rs",
                "pub fn s() -> u32 {\n    super::super::total()\n}\n",
            ),
            (
                "src/main.rs",
                "use shop_keeper::total;\nfn main() {\n    total();\n}\n",
            ),
            (
                "src/bin/tool.rs",
                "use crate::total;\nfn main() {\n    total();\n}\n",
            ),
            ("src/other.rs", "pub fn g() -> u32 {\n    total()\n}\n"),
            (
                "tests/t.rs",
                "use shop_keeper::total;\n#[test]\nfn t() {\n    total();\n}\n",
            ),
        ],
        "src/lib.rs",
        &lib(2),
    );
    assert_eq!(
        uses_of(&repo, "total"),
        "src/main.rs:3 src/shop.rs:3 | src/bin/tool.rs:3 src/other.rs:2 src/shop/till.rs:2 / tests tests/t.rs:4 | -",
        "a binary's crate:: is its own; other.rs names nothing"
    );
}

#[test]
fn a_public_module_declared_at_the_root_is_not_imported_by_every_file_that_names_the_crate() {
    let repo = changed(
        &[
            (
                "src/lib.rs",
                "pub mod cart;\npub mod basket;\npub mod other;\n",
            ),
            ("src/cart.rs", "pub fn count() -> u32 {\n    1\n}\n"),
            ("src/basket.rs", "pub fn count() -> u32 {\n    1\n}\n"),
            (
                "src/other.rs",
                "use crate::basket;\nfn on() {\n    basket::count();\n}\n",
            ),
            (
                "src/till.rs",
                "use crate::cart;\nfn on() {\n    cart::count();\n}\n",
            ),
        ],
        "src/cart.rs",
        "pub fn count() -> u32 {\n    2\n}\n",
    );
    assert_eq!(
        uses_of(&repo, "count"),
        "src/till.rs:3 | src/other.rs:3 / tests - | -",
        "other.rs imports basket's count, not cart's"
    );
}
