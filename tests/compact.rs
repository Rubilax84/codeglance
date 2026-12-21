mod support;

use codeglance::outline::{Outline, Outliners, UNREADABLE};
use codeglance::render::file_outline_compact;
use codeglance::review::{
    CHAIN_DEPTH_MAX, DEFINITIONS_MAX, ROWS_MAX, uses_of_compact, verdict_at_compact,
};
use codeglance::stats::{
    self, Agent, Arms, Breakdown, Bucket, Cost, Counts, Episode, Rebuilds, Session,
};
use std::process::{Command, Output};
use support::TempRepo;
use support::review::review_with;

fn run(cwd: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

#[test]
fn file_compact_collapses_equal_endpoints_and_preserves_visibility_and_warnings() {
    let repo = TempRepo::new();
    repo.write(
        "src/sample.ts",
        "export const ONE = 1;\nconst SECRET = 2;\nexport function greet(name: string) {\n  return name;\n}\n",
    )
    .write("src/broken.ts", "export function broken( {\n")
    .commit();

    let default = run(repo.root(), &["file", "src/sample.ts"]);
    let compact = run(repo.root(), &["file", "src/sample.ts", "--compact"]);
    assert!(default.status.success() && compact.status.success());
    assert_eq!(stderr(&default), stderr(&compact));
    let def_text = stdout(&default);
    let cmp_text = stdout(&compact);
    assert!(def_text.contains("export const ONE L1-1"), "{def_text}");
    assert!(cmp_text.contains("1 export const ONE"), "{cmp_text}");
    assert!(!cmp_text.contains("1-1"), "{cmp_text}");
    assert!(cmp_text.contains("2 const SECRET"), "{cmp_text}");
    assert!(cmp_text.contains("3-5 export function greet"), "{cmp_text}");
    assert!(cmp_text.contains("5 lines"), "{cmp_text}");
    assert!(cmp_text.len() < def_text.len());

    let broken = run(repo.root(), &["file", "src/broken.ts", "--compact"]);
    assert!(broken.status.success());
    assert!(
        stdout(&broken).contains("parse errors: outline may be incomplete"),
        "{}",
        stdout(&broken)
    );
}

#[test]
fn file_compact_works_outside_a_repository() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("alone.ts");
    std::fs::write(&file, "export const SINGLE = 42;\n").unwrap();

    let out = run(dir.path(), &["file", "alone.ts", "--compact"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "1 export const SINGLE\n1 lines\n");
}

#[test]
fn uses_compact_keeps_paths_ranges_kinds_names_warnings_and_exit_codes() {
    let repo = TempRepo::new();
    repo.write(
        "src/math.ts",
        "export function exact_Sum(a: number, b: number) {\n  return a + b;\n}\n",
    )
    .write(
        "src/app.ts",
        "import { exact_Sum } from './math';\nexport function run() {\n  return exact_Sum(1, 2);\n}\n",
    )
    .write("src/dup1.ts", "export function dup() { return 1; }\n")
    .write("src/dup2.ts", "export function dup() { return 2; }\n")
    .commit();

    // Unique name: exit 0
    let default = run(repo.root(), &["uses", "exact_Sum", "--depth", "2"]);
    let compact = run(
        repo.root(),
        &["uses", "exact_Sum", "--depth", "2", "--compact"],
    );
    assert_eq!(default.status.code(), Some(0));
    assert_eq!(compact.status.code(), Some(0));
    assert_eq!(stderr(&default), stderr(&compact));
    let text = stdout(&compact);
    assert!(text.contains("src/math.ts\n"), "{text}");
    assert!(text.contains(" 1-3 function exact_Sum"), "{text}");
    assert!(text.contains("used 1: src/app.ts:3 run"), "{text}");
    assert!(text.contains("tests 0"), "{text}");
    assert!(text.contains("uses: by name, not type"), "{text}");
    assert!(text.contains("used=same file/import"), "{text}");
    assert!(text.len() < stdout(&default).len(), "{text}");

    // Ambiguous name: exit 3
    let dup_def = run(repo.root(), &["uses", "dup"]);
    let dup_cmp = run(repo.root(), &["uses", "dup", "--compact"]);
    assert_eq!(dup_def.status.code(), Some(3));
    assert_eq!(dup_cmp.status.code(), Some(3));
    let dup_text = stdout(&dup_cmp);
    assert!(dup_text.contains("2 defs `dup`"), "{dup_text}");
    assert!(dup_text.contains("src/dup1.ts"), "{dup_text}");
    assert!(dup_text.contains("src/dup2.ts"), "{dup_text}");

    // Missing name: exit 4
    let miss_def = run(repo.root(), &["uses", "nonexistent_Symbol"]);
    let miss_cmp = run(repo.root(), &["uses", "nonexistent_Symbol", "--compact"]);
    assert_eq!(miss_def.status.code(), Some(4));
    assert_eq!(miss_cmp.status.code(), Some(4));
    assert_eq!(stdout(&miss_def), stdout(&miss_cmp));
}

#[test]
fn review_compact_preserves_headers_warnings_strict_stderr_and_exit_code() {
    let repo = TempRepo::new();
    let mut methods = String::new();
    for i in 0..16 {
        methods.push_str(&format!("  m{i}() {{ return {i}; }}\n"));
    }
    repo.write(
        "src/big.ts",
        &format!("export class BigBox {{\n  a = 1;\n{methods}}}\n"),
    )
    .commit();

    // Uncommitted edit adding one more method to BigBox so it is grown and past the limit
    let mut methods_after = methods;
    methods_after.push_str("  extra_Method() { return 99; }\n");
    repo.write(
        "src/big.ts",
        &format!("export class BigBox {{\n  a = 1;\n{methods_after}}}\n"),
    );

    let default = run(repo.root(), &["review", "--diff", "HEAD", "--strict"]);
    let compact = run(
        repo.root(),
        &["review", "--diff", "HEAD", "--strict", "--compact"],
    );
    assert_eq!(default.status.code(), Some(2));
    assert_eq!(compact.status.code(), Some(2));
    assert_eq!(stderr(&default), stderr(&compact));
    assert!(!stderr(&compact).is_empty());

    let text = stdout(&compact);
    assert!(text.contains("src/big.ts\n"), "{text}");
    assert!(text.contains("BigBox.extra_Method"), "{text}");
    assert!(text.contains("grown types (read whole):"), "{text}");
    assert!(text.contains("BigBox class"), "{text}");
    assert!(text.contains("uses: code identifiers only"), "{text}");
    assert!(text.contains("by-name=unimported"), "{text}");
    assert!(
        text.contains("similar: codeglance similar --diff HEAD"),
        "{text}"
    );
    assert!(text.len() < stdout(&default).len(), "{text}");
}

#[test]
fn review_compact_reports_no_changed_definitions() {
    let repo = TempRepo::new();
    repo.write("src/a.ts", "export function a() {}\n").commit();

    let out = run(repo.root(), &["review", "--diff", "HEAD", "--compact"]);
    assert!(out.status.success());
    assert_eq!(
        stdout(&out),
        "no changed definitions (tests excluded) since HEAD\n"
    );
}

#[test]
fn stats_compact_is_one_line_per_session_and_scope_with_units() {
    assert_eq!(stats::report_compact_of(&[]), "no sessions");

    let mut breakdown = Breakdown::default();
    breakdown.record_transcript(false, 10);
    breakdown.record_transcript(true, 4);
    breakdown.read_by_ext.insert(
        "rs",
        Bucket {
            calls: 3,
            bytes: 2048,
        },
    );
    breakdown.other.insert(
        "Bash".into(),
        Bucket {
            calls: 2,
            bytes: 512,
        },
    );
    let mut counts = Counts {
        grep: 2,
        grep_in_bash: 1,
        lsp: 0,
        read_whole: 1,
        read_range: 4,
        hinted_outside: 1,
        breakdown,
        cost: Cost {
            responses: 3,
            input: 100,
            write_5m: 200,
            write_1h: 50,
            read: 4000,
            output: 300,
            writes_recorded: true,
            rebuilds: Rebuilds {
                expired: 1,
                ..Rebuilds::default()
            },
        },
        ..Counts::default()
    };
    counts.codeglance.insert("map_file".into(), 3);
    counts.add_output("codeglance", 1024);
    counts.add_output("grep", 512);
    counts.episodes.record(
        "claude-opus".into(),
        false,
        Episode {
            t_pre: 5,
            t_removable: 2,
            seconds: Some(4),
            looking_bytes: 1024,
        },
    );
    let mut arms = Arms::default();
    arms.add(
        codeglance::sessions::arm::Arm::Orientation,
        &Counts::default(),
    );

    let s1 = Session {
        name: "aaaaaaaa-1111".into(),
        agent: Agent::Claude,
        date: "2026-12-20".into(),
        counted_from: None,
        subagents: Some(1),
        counts,
        arms,
    };
    let s2 = Session {
        name: "bbbbbbbb-2222".into(),
        agent: Agent::Codex,
        date: "2026-12-19".into(),
        counted_from: Some("12-18".into()),
        subagents: None,
        counts: Counts::default(),
        arms: Arms::default(),
    };

    let text = stats::report_compact_of(&[s1, s2]);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].contains("2 sess 1 sub"), "{text}");
    assert!(
        lines[1].starts_with(
            "aaaaaaaa claude 2026-12-20 cg=3 grep=3(b=1) lsp=0 rw=1 rr=4 hint=1 cost="
        ),
        "{}",
        lines[1]
    );
    assert!(lines[1].contains("tok("), "{}", lines[1]);
    assert!(lines[1].contains("reb=1(exp=1)"), "{}", lines[1]);
    assert!(
        lines[2].starts_with("bbbbbbbb codex 2026-12-19 from=12-18 cg=0"),
        "{}",
        lines[2]
    );
    assert!(text.contains("\nclaude: "), "{text}");
    assert!(text.contains("\ncodex: "), "{text}");
    assert!(text.contains("\nall: "), "{text}");
    assert!(text.contains("\ncg-tools: map_file=3"), "{text}");
    assert!(text.contains("\nans: cg=1.0KB grep=512B(b=0B)"), "{text}");
    assert!(text.contains("\nreads: rs=3c/2.0KB"), "{text}");
    assert!(text.contains("\nrest: Bash=2c/512B"), "{text}");
    assert!(text.contains("\nturns: main=10t/1tr sub=4t/1tr"), "{text}");
    assert!(
        text.contains("\npre-edit: claude-opus/main ep=1 tpre=5/p90=5 rem=2 4s 1.0KB"),
        "{text}"
    );
    assert!(text.contains("\narm orientation: sub=1"), "{text}");
    assert!(text.ends_with("cg: 50% of 6 lookups"), "{text}");
}

#[test]
fn stats_json_and_adoption_are_identical_with_compact() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join(".claude");
    let project = config.join("projects").join("proj");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("session.jsonl"),
        "{\"type\":\"assistant\",\"timestamp\":\"2026-12-20T12:00:00Z\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"1\",\"name\":\"Grep\",\"input\":{\"pattern\":\"foo\"}}]}}\n",
    )
    .unwrap();
    let repo = TempRepo::new();
    let cfg = config.to_str().unwrap();

    for base in [
        vec!["stats", "--config-dir", cfg, "--days", "36500", "--json"],
        vec![
            "stats",
            "--config-dir",
            cfg,
            "--days",
            "36500",
            "--adoption",
        ],
        vec![
            "stats",
            "--config-dir",
            cfg,
            "--days",
            "36500",
            "--adoption",
            "--json",
        ],
    ] {
        let mut with_compact = base.clone();
        with_compact.push("--compact");
        let a = run(repo.root(), &base);
        let b = run(repo.root(), &with_compact);
        assert!(a.status.success(), "{base:?}: {}", stderr(&a));
        assert!(stdout(&a).contains("grep"), "{base:?}: {}", stdout(&a));
        assert_eq!(a.status.code(), b.status.code(), "{base:?}");
        assert_eq!(a.stdout, b.stdout, "{base:?}");
        assert_eq!(a.stderr, b.stderr, "{base:?}");
    }

    let text = run(
        repo.root(),
        &["stats", "--config-dir", cfg, "--days", "36500", "--compact"],
    );
    assert!(text.status.success(), "{}", stderr(&text));
    assert!(
        stdout(&text).contains("\nall: cg=0 grep=1(b=0)"),
        "{}",
        stdout(&text)
    );
}

#[test]
fn file_compact_keeps_notes_counts_and_says_why_a_file_has_no_outline() {
    let repo = TempRepo::new();
    repo.write(
        "src/cart.rs",
        "// WHY: one file\nstruct Cart {\n    total: u32,\n}\nimpl Cart {\n    fn total(&self) -> u32 {\n        // SAFETY: cents\n        self.total\n    }\n}\n// NOTE: the end\n",
    )
    .write("src/large.ts", &"x\n".repeat(600_000))
    .write("src/data.ts", "a\0b\n")
    .write(
        "src/page.ts",
        "@Component({})\nexport class Page {\n  constructor(private api: Api) {}\n}\n",
    )
    .commit();
    let shown = |path: &str| stdout(&run(repo.root(), &["file", path, "--compact"]));
    assert_eq!(
        shown("src/cart.rs"),
        "1 WHY: one file\n2-4 struct Cart 1f 1m\n5-10 impl Cart 1m\n 6-9 method total\n  7 SAFETY: cents\n11 NOTE: the end\n11 lines\n"
    );
    assert_eq!(shown("src/large.ts"), "too large (>1 MiB)\n");
    assert_eq!(shown("src/data.ts"), "binary\n");
    let page = shown("src/page.ts");
    assert!(page.contains("export @Component class Page"), "{page}");
    assert!(page.contains(" 1i\n"), "{page}");
    assert!(page.contains("\n 3 constructor\n"), "{page}");

    let dir = run(repo.root(), &["file", "src", "--compact"]);
    assert!(!dir.status.success());
    assert_eq!(stderr(&dir), stderr(&run(repo.root(), &["file", "src"])));
}

#[test]
fn uses_compact_counts_the_definitions_it_does_not_follow_and_the_levels_it_caps() {
    let repo = TempRepo::new();
    for n in 0..DEFINITIONS_MAX + 2 {
        repo.write(&format!("src/def{n}.ts"), "export function many() {}\n");
    }
    repo.write("src/core.ts", "export function core() {}\n")
        .write(
            "src/mid.ts",
            "import { core } from './core';\nexport function mid() {\n  core();\n}\n",
        )
        .write(
            "src/top.ts",
            "import { mid } from './mid';\nexport function top() {\n  mid();\n}\n",
        )
        .commit();
    let review = review_with(&repo, Outliners::code);
    let shown = |name: &str, depth| uses_of_compact(&review, name, depth).unwrap().text;

    let many = shown("many", 1);
    assert!(
        many.starts_with("7 defs `many`; Class.method picks one\n"),
        "{many}"
    );
    assert!(many.contains("\n+2 more, not followed:\n"), "{many}");

    let direct = shown("core", 1);
    assert!(!direct.contains("callers"), "{direct}");
    let deep = shown("core", CHAIN_DEPTH_MAX);
    assert!(deep.contains("\n  callers 2^: top\n"), "{deep}");
    assert!(
        deep.contains("callers/tests-via: by name, approximate"),
        "{deep}"
    );
    assert!(!deep.contains("capped"), "{deep}");
    let capped = shown("core", CHAIN_DEPTH_MAX + 1);
    assert_eq!(capped.replace("callers capped at 5\n", ""), deep);
    assert!(capped.contains("callers capped at 5\n"), "{capped}");
}

#[test]
fn review_compact_follows_callers_and_counts_the_definitions_past_the_most() {
    let repo = TempRepo::new();
    let functions = |body: usize| -> String {
        (0..ROWS_MAX + 2)
            .map(|n| format!("export function f{n:03}() {{ return {body}; }}\n"))
            .collect()
    };
    repo.write("src/a.ts", &functions(1))
        .write(
            "src/b.ts",
            "import { f000 } from './a';\nexport function mid() {\n  f000();\n}\n",
        )
        .write(
            "src/c.ts",
            "import { mid } from './b';\nexport function top() {\n  mid();\n}\n",
        )
        .commit();
    repo.write("src/a.ts", &functions(2));
    let review = review_with(&repo, Outliners::code);
    let text = verdict_at_compact(&review, "HEAD", 2).unwrap().text;
    assert!(text.contains("\n  callers 2^: top\n"), "{text}");
    assert!(
        text.contains("\n+2 more definitions (review in parts)\n"),
        "{text}"
    );
    assert!(
        text.contains("\ncallers/tests-via: by name, approximate"),
        "{text}"
    );
}

#[test]
fn an_unreadable_file_is_said_in_one_word() {
    let outline = Outline {
        parsed_as: UNREADABLE.to_owned(),
        lines: 0,
        symbols: vec![],
        parse_errors: false,
        notes: vec![],
    };
    assert_eq!(file_outline_compact(&outline), "unreadable");
}
