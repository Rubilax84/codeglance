//! A TypeScript namespace, module and `declare global` hold what they
//! declare: an outline lists them as modules with their members inside.

mod support;

use codeglance::nesting::MOST_NESTED;
use codeglance::outline::{Outliner, TypeScript};
use support::flat_outline;

#[test]
fn a_namespace_holds_what_it_declares_wherever_it_is_written() {
    let source = "\
namespace Top { export function a() {} }
export namespace Shop {
  export class Cart { total() {} }
  namespace Inner.Deep { const b = 1; }
}
declare namespace Lib { function c(): void; }
declare module 'pkg' { export function d(): void; }
declare module \"other\";
declare global {
  interface Window { e: string }
}
module Legacy { function f() {} }
";
    assert_eq!(
        flat_outline(&TypeScript, source),
        [
            "mod Top 1-1",
            "  export function a 1-1",
            "export mod Shop 2-5",
            "  export class Cart 3-3",
            "    method total 3-3",
            "  mod Inner.Deep 4-4",
            "    const b 4-4",
            "mod Lib 6-6",
            "  function c 6-6",
            "mod pkg 7-7",
            "  export function d 7-7",
            "mod other 8-8",
            "mod global 9-11",
            "  interface Window 10-10",
            "mod Legacy 12-12",
            "  function f 12-12",
        ]
    );
}

#[test]
fn namespaces_nested_past_the_limit_are_outlined_down_to_it() {
    let levels = |n: usize| {
        support::depth(
            &TypeScript
                .outline(&support::nested("namespace A { ", "}", n))
                .unwrap(),
        )
    };
    assert_eq!(levels(3), 3);
    assert_eq!(levels(MOST_NESTED + 1), MOST_NESTED + 1);
    assert_eq!(levels(MOST_NESTED + 5), MOST_NESTED + 1);
}
