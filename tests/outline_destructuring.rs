//! A destructuring declaration outlines every name it binds - the Redux
//! Toolkit idiom `export const { useGetOrdersQuery } = ordersApi` among
//! them - with the declaration's keyword and lines, in JavaScript,
//! TypeScript and TSX alike, and `find` and `read` reach each name.

mod support;

use codeglance::outline::{JavaScript, Outliner, Tsx, TypeScript};
use support::TempRepo;

/// `export? kind name start-end`, one a symbol.
fn flat(outliner: &dyn Outliner, source: &str) -> Vec<String> {
    outliner
        .outline(source)
        .unwrap()
        .iter()
        .map(|symbol| {
            format!(
                "{}{} {} {}-{}",
                if symbol.exported { "export " } else { "" },
                symbol.kind.label(),
                symbol.name,
                symbol.start_line,
                symbol.end_line
            )
        })
        .collect()
}

fn every_grammar(source: &str, expected: &[&str]) {
    for outliner in [&TypeScript as &dyn Outliner, &JavaScript, &Tsx] {
        assert_eq!(flat(outliner, source), expected, "{source}");
    }
}

#[test]
fn an_object_pattern_binds_each_shorthand_name() {
    every_grammar(
        "export const { useGetOrdersQuery, useAddOrderMutation } = ordersApi;\n",
        &[
            "export const useGetOrdersQuery 1-1",
            "export const useAddOrderMutation 1-1",
        ],
    );
}

#[test]
fn a_renamed_property_binds_its_value_not_its_key() {
    every_grammar(
        "export const { actions: orderActions, reducer } = slice;\n",
        &["export const orderActions 1-1", "export const reducer 1-1"],
    );
}

#[test]
fn defaults_bind_their_name_and_not_the_default_value() {
    every_grammar(
        "let { a = one, b: c = two } = options;\nvar [d = three] = list;\n",
        &["let a 1-1", "let c 1-1", "var d 2-2"],
    );
}

#[test]
fn rest_elements_bind_their_name() {
    every_grammar(
        "const { first, ...others } = all;\nconst [head, ...tail] = items;\n",
        &[
            "const first 1-1",
            "const others 1-1",
            "const head 2-2",
            "const tail 2-2",
        ],
    );
}

#[test]
fn an_array_pattern_binds_each_element_and_skips_holes() {
    every_grammar(
        "export const [gamma, , delta] = pair();\n",
        &["export const gamma 1-1", "export const delta 1-1"],
    );
}

#[test]
fn nested_patterns_bind_their_innermost_names() {
    every_grammar(
        "const {\n  outer: { inner, deep: [x, { y }] },\n  list: [z],\n} = config;\n",
        &[
            "const inner 1-4",
            "const x 1-4",
            "const y 1-4",
            "const z 1-4",
        ],
    );
}

#[test]
fn a_pattern_among_several_declarators_spans_its_own_declarator() {
    every_grammar(
        "let plain = 1,\n  { a, b } = obj;\n",
        &["let plain 1-1", "let a 2-2", "let b 2-2"],
    );
}

#[test]
fn find_and_read_reach_a_destructured_name() {
    let repo = TempRepo::new();
    repo.write(
        "src/orders-api.ts",
        "import { api } from './api';\n\
         \n\
         export const {\n  useGetOrdersQuery,\n  useAddOrderMutation,\n} = api;\n",
    )
    .commit();
    let (tools, _) = repo.tools();
    let found = tools.find_symbol("useGetOrdersQuery", None).unwrap();
    assert!(
        found.contains("src/orders-api.ts:3  const  useGetOrdersQuery"),
        "{found}"
    );
    assert_eq!(
        tools.read_symbol("useAddOrderMutation", None).unwrap(),
        "src/orders-api.ts:3-6  const  useAddOrderMutation\n\
         3\texport const {\n\
         4\t  useGetOrdersQuery,\n\
         5\t  useAddOrderMutation,\n\
         6\t} = api;"
    );
}
