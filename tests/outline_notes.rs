//! `WHY:`, `NOTE:` and `SAFETY:` comments in the outline of a file: under
//! the definition they stand in, at file level outside any, in every
//! language outlined, and never from a string, a lowercase marker or the
//! middle of a comment.

mod support;

use codeglance::cache::MemoryCache;
use codeglance::grammar::{Grammars, Unavailable};
use codeglance::outline::{
    CSharp, Go, Java, JavaScript, Loaded, Marker, Outline, Outliner, Outliners, Python, Rust, Sfc,
    Tsx, TypeScript,
};
use codeglance::outlines::Outlines;
use codeglance::render;
use std::sync::Arc;
use support::TempRepo;
use tree_sitter::Language;

fn outline_of(outliner: impl Outliner + 'static, path: &str, source: &str) -> Outline {
    let outlines = Outlines::new(
        Box::<MemoryCache>::default(),
        Outliners::new(vec![Box::new(outliner)]),
    );
    outlines.parse(path, source.as_bytes())
}

fn shown_of(outliner: impl Outliner + 'static, path: &str, source: &str) -> String {
    render::file_outline(&outline_of(outliner, path, source))
}

/// What the cut of a long first line leaves of 130 `x`.
fn cut_long() -> String {
    format!("{}…", "x".repeat(100))
}

fn long() -> String {
    "x".repeat(130)
}

#[test]
fn rust_notes_stand_under_their_function_or_at_file_level() {
    let source = format!(
        "// WHY: the file is one decision\nfn pay() {{\n    // SAFETY: the buffer was checked\n    let s = \"// WHY: not a note\";\n    // why: lowercase\n    // note: lowercase\n    // see NOTE: not first\n}}\n/// NOTE: {}\nfn load() {{}}\n",
        long()
    );
    assert_eq!(
        shown_of(Rust, "a.rs", &source),
        format!(
            "WHY L1: the file is one decision\nfunction pay L2-8\n  SAFETY L3: the buffer was checked\nNOTE L9: {}\nfunction load L10-10\n10 lines",
            cut_long()
        )
    );
}

#[test]
fn rust_notes_stand_in_the_method_of_an_impl() {
    let source = "struct Cart;\nimpl Cart {\n    fn total(&self) {\n        // WHY: cents, not floats\n    }\n}\n";
    let shown = shown_of(Rust, "a.rs", source);
    assert!(
        shown.contains("method total L3-5\n    WHY L4: cents, not floats"),
        "{shown}"
    );
}

#[test]
fn rust_block_comments_give_a_note_on_the_opening_line_and_on_a_margin_line() {
    let source = "/* WHY: first */\n/**\n * NOTE: second\n * not a note\n */\nfn f() {}\n/*! SAFETY: third */\n";
    let notes = outline_of(Rust, "a.rs", source).notes;
    let seen: Vec<_> = notes
        .iter()
        .map(|n| (n.marker, n.line, n.text.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (Marker::Why, 1, "first"),
            (Marker::Note, 3, "second"),
            (Marker::Safety, 7, "third")
        ]
    );
}

#[test]
fn a_marker_needs_its_colon_and_its_case() {
    let source =
        "// WHY no colon\n// WHYX: nope\n// Why: nope\n// WHY : nope\n// NOTE:\nfn f() {}\n";
    let shown = shown_of(Rust, "a.rs", source);
    assert_eq!(shown, "NOTE L5\nfunction f L6-6\n6 lines");
}

#[test]
fn typescript_tsx_and_javascript_notes() {
    let source = format!(
        "// WHY: file level\nexport function pay() {{\n  // SAFETY: checked\n  const s = '// WHY: string';\n  const t = `/* NOTE: template */`;\n  // why: lower\n  /* NOTE: {} */\n}}\n",
        long()
    );
    let expected = format!(
        "WHY L1: file level\nexport function pay L2-8\n  SAFETY L3: checked\n  NOTE L7: {}\n8 lines",
        cut_long()
    );
    assert_eq!(shown_of(TypeScript, "a.ts", &source), expected);
    assert_eq!(shown_of(Tsx, "a.tsx", &source), expected);
    assert_eq!(shown_of(JavaScript, "a.js", &source), expected);
}

#[test]
fn a_javadoc_style_margin_line_is_a_note_in_a_class_member() {
    let source = "export class Cart {\n  /**\n   * WHY: cents\n   */\n  total() {}\n}\n";
    let shown = shown_of(TypeScript, "a.ts", source);
    assert!(shown.contains("class Cart L1-6"), "{shown}");
    assert!(shown.contains("  WHY L3: cents"), "{shown}");
}

#[test]
fn python_notes_and_not_a_docstring_or_a_string() {
    let source = format!(
        "# WHY: file level\ndef pay():\n    # SAFETY: checked\n    s = '# WHY: string'\n    \"\"\"NOTE: docstring is no comment\"\"\"\n    # why: lower\n    # NOTE: {}\n",
        long()
    );
    assert_eq!(
        shown_of(Python, "a.py", &source),
        format!(
            "WHY L1: file level\nexport function pay L2-7\n  SAFETY L3: checked\n  NOTE L7: {}\n7 lines",
            cut_long()
        )
    );
}

#[test]
fn go_notes() {
    let source = format!(
        "package shop\n\n// WHY: file level\nfunc Pay() {{\n\t// SAFETY: checked\n\ts := \"// WHY: string\"\n\t// why: lower\n\t/* NOTE: {} */\n}}\n",
        long()
    );
    assert_eq!(
        shown_of(Go, "a.go", &source),
        format!(
            "WHY L3: file level\nexport function Pay L4-9\n  SAFETY L5: checked\n  NOTE L8: {}\n9 lines",
            cut_long()
        )
    );
}

#[test]
fn java_notes() {
    let source = format!(
        "// WHY: file level\npublic class Cart {{\n    public int total() {{\n        // SAFETY: checked\n        String s = \"// WHY: string\";\n        // why: lower\n        /* NOTE: {} */\n        return 0;\n    }}\n}}\n",
        long()
    );
    let shown = shown_of(Java, "A.java", &source);
    assert!(
        shown.starts_with("WHY L1: file level\nexport class Cart L2-10"),
        "{shown}"
    );
    assert!(
        shown.contains(&format!(
            "  export method total L3-9\n    SAFETY L4: checked\n    NOTE L7: {}",
            cut_long()
        )),
        "{shown}"
    );
    assert!(
        !shown.contains("string") && !shown.contains("lower"),
        "{shown}"
    );
}

struct Csharp;

impl Grammars for Csharp {
    fn claims(&self, language: &str, extension: &str) -> bool {
        language == "csharp" && extension == "cs"
    }
    fn load(&self, _: &str) -> Result<Language, Unavailable> {
        Ok(Language::new(tree_sitter_c_sharp::LANGUAGE))
    }
}

#[test]
fn csharp_notes() {
    let source = format!(
        "// WHY: file level\npublic class Cart\n{{\n    public int Total()\n    {{\n        // SAFETY: checked\n        var s = \"// WHY: string\";\n        // why: lower\n        /// NOTE: {}\n        return 0;\n    }}\n}}\n",
        long()
    );
    let shown = shown_of(Loaded::new(CSharp, Arc::new(Csharp)), "A.cs", &source);
    assert!(shown.starts_with("WHY L1: file level\n"), "{shown}");
    assert!(shown.contains("    SAFETY L6: checked"), "{shown}");
    assert!(
        shown.contains(&format!("    NOTE L9: {}", cut_long())),
        "{shown}"
    );
    assert!(
        !shown.contains("string") && !shown.contains("lower"),
        "{shown}"
    );
}

#[test]
fn a_note_in_a_script_block_is_on_its_line_of_the_file() {
    let source = "<template><p /></template>\n<script setup lang=\"ts\">\n// WHY: block level\nexport function total() {\n  // SAFETY: checked\n}\n</script>\n";
    let shown = shown_of(Sfc::vue(), "a.vue", source);
    assert_eq!(
        shown,
        "WHY L3: block level\nexport function total L4-6\n  SAFETY L5: checked\n7 lines"
    );
}

#[test]
fn markdown_is_outlined_without_notes() {
    let outline = outline_of(
        codeglance::outline::Markdown,
        "a.md",
        "# Title\n\n<!-- WHY: html comment -->\n\n// WHY: not code\n",
    );
    assert!(outline.notes.is_empty());
}

#[test]
fn a_note_is_written_to_the_cache_and_read_back_and_a_forged_one_is_refused() {
    let outline = outline_of(Rust, "a.rs", "// WHY: kept\nfn f() {}\n");
    assert!(outline.is_sound());
    let json = serde_json::to_string(&outline).unwrap();
    assert!(json.contains("\"marker\":\"WHY\""), "{json}");
    assert_eq!(serde_json::from_str::<Outline>(&json).unwrap(), outline);
    // an entry written before notes existed has none
    let old = json.replace(
        ",\"notes\":[{\"marker\":\"WHY\",\"line\":1,\"text\":\"kept\"}]",
        "",
    );
    assert!(
        serde_json::from_str::<Outline>(&old)
            .unwrap()
            .notes
            .is_empty()
    );
    for forged in [
        json.replace("\"line\":1,", "\"line\":99,"),
        json.replace("kept", "a\\u2029b"),
        json.replace("kept", &"y".repeat(500)),
    ] {
        assert!(!serde_json::from_str::<Outline>(&forged).unwrap().is_sound());
    }
}

#[test]
fn a_note_is_shown_as_text_alone() {
    let outline = outline_of(Rust, "a.rs", "// WHY: a\u{2029}WHY L9: forged\nfn f() {}\n");
    assert_eq!(outline.notes[0].text, "a\u{FFFD}WHY L9: forged");
    assert!(!render::file_outline(&outline).contains("\nWHY L9"));
}

#[test]
fn the_cli_prints_notes_in_the_outline_of_a_file() {
    let repo = TempRepo::new();
    repo.write(
        "src/pay.rs",
        "// WHY: file level\nfn pay() {\n    // SAFETY: checked\n}\n",
    )
    .commit();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["file", "src/pay.rs"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "WHY L1: file level\nfunction pay L2-4\n  SAFETY L3: checked\n4 lines\n"
    );
}

#[test]
fn a_note_that_was_not_shown_is_shown_when_it_is_printed() {
    let mut outline = outline_of(Rust, "a.rs", "fn f() {}\n");
    outline.notes.push(codeglance::outline::Note {
        marker: Marker::Why,
        line: 1,
        text: "a\u{2029}WHY L9: forged".to_owned(),
    });
    assert!(!render::file_outline(&outline).contains('\u{2029}'));
}
