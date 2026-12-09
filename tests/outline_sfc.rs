mod support;

use codeglance::outline::{Outliner, Outliners, Sfc};
use support::flat_outline;

#[test]
fn supports_the_three_extensions_and_is_code() {
    assert_eq!(Sfc::vue().language(), "vue");
    assert_eq!(Sfc::svelte().language(), "svelte");
    assert_eq!(Sfc::astro().language(), "astro");
    assert!(Sfc::vue().supports("src/App.VUE"));
    assert!(Sfc::svelte().supports("Card.svelte"));
    assert!(Sfc::astro().supports("pages/index.astro"));
    assert!(!Sfc::vue().supports("a.svelte"));
    let code = Outliners::code();
    for path in ["a.vue", "a.svelte", "a.astro"] {
        assert!(code.for_path(path).is_some(), "{path}");
        // one grammar cannot read the whole file: its regions come from lines
        assert!(code.grammar(path).is_none(), "{path}");
    }
}

#[test]
fn vue_script_setup_in_typescript_is_shifted_to_its_lines() {
    let source = "\
<template>
  <p>{{ total }}</p>
</template>

<script setup lang=\"ts\">
import { ref } from 'vue';

interface Props { id: number }

export function total(a: number): number {
  return a;
}
</script>

<style scoped>
p { color: red; }
</style>
";
    assert_eq!(
        flat_outline(&Sfc::vue(), source),
        ["interface Props 8-8", "export function total 10-12"]
    );
}

#[test]
fn a_script_without_lang_is_javascript_and_lang_ts_is_typescript() {
    let js = "<script>\nexport default { name: 'a' };\nfunction f() {}\n</script>\n";
    assert_eq!(flat_outline(&Sfc::vue(), js), ["function f 3-3"]);
    // a TypeScript-only declaration is read only where the script says ts
    let ts_only = "<script>\ninterface P { a: number }\n</script>\n";
    assert!(flat_outline(&Sfc::vue(), ts_only).is_empty());
    let ts = "<script lang='typescript'>\ninterface P { a: number }\n</script>\n";
    assert_eq!(flat_outline(&Sfc::vue(), ts), ["interface P 2-2"]);
    let tsx = "<script lang=\"tsx\">\ninterface P { a: number }\nexport const C = () => <div />;\n</script>\n";
    assert_eq!(
        flat_outline(&Sfc::vue(), tsx),
        ["interface P 2-2", "export const C 3-3"]
    );
}

#[test]
fn svelte_multi_line_opening_tag_and_two_script_blocks() {
    let source = "\
<script
  context=\"module\"
  lang=\"ts\"
>
  export const KEY = 1;
</script>

<script lang=\"ts\">
  export let name: string;

  function greet(): string {
    return name;
  }
</script>

<h1>{greet()}</h1>
";
    assert_eq!(
        flat_outline(&Sfc::svelte(), source),
        [
            "export const KEY 5-5",
            "export let name 9-9",
            "function greet 11-13"
        ]
    );
}

#[test]
fn astro_frontmatter_and_a_body_script_are_typescript() {
    let source = "\
---
import Layout from '../Layout.astro';
interface Props { title: string }
const { title } = Astro.props;
---
<Layout title={title}>
  <h1>{title}</h1>
</Layout>

<script>
  function track(event: string) {}
</script>
";
    assert_eq!(
        flat_outline(&Sfc::astro(), source),
        [
            "interface Props 3-3",
            "const title 4-4",
            "function track 11-11"
        ]
    );
}

#[test]
fn a_file_with_no_script_has_an_empty_outline() {
    for sfc in [Sfc::vue(), Sfc::svelte(), Sfc::astro()] {
        let source = "<template><p>hi</p></template>\n<style>p {}</style>\n";
        assert!(sfc.outline(source).unwrap().is_empty());
        assert!(sfc.outline("").unwrap().is_empty());
    }
    // the fence is Astro's alone; an unclosed one is no frontmatter
    assert!(
        Sfc::vue()
            .outline("---\nfunction f() {}\n---\n")
            .unwrap()
            .is_empty()
    );
    assert!(
        Sfc::astro()
            .outline("---\nfunction f() {}\n")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_external_script_a_look_alike_tag_and_a_one_line_block() {
    let source = "\
<script src=\"/a.js\"></script>
<script src=\"/b.js\" />
function outside() {}
<scripts>function no() {}</scripts>
<script>function one() {}</script>
<script>
function two() {}
</script>
";
    assert_eq!(
        flat_outline(&Sfc::vue(), source),
        ["function one 5-5", "function two 7-7"]
    );
}

#[test]
fn a_class_in_a_script_shifts_its_children_and_name_line() {
    let source = "\
<template/>
<script lang=\"ts\">
@Component
export class A {
  @Input()
  size = 1;
  go() {}
}
</script>
";
    assert_eq!(
        flat_outline(&Sfc::vue(), source),
        [
            "export @Component class A 3-8 (name at 4)",
            "  method go 7-7"
        ]
    );
}

#[test]
fn an_unclosed_script_reads_to_the_end() {
    assert_eq!(
        flat_outline(&Sfc::vue(), "<script>\nfunction f() {}\n"),
        ["function f 2-2"]
    );
}
