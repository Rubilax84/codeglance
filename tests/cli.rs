mod support;

use codeglance::embed::MODEL_ENV;
use std::process::Command;
use support::TempRepo;

#[test]
fn without_a_model_index_and_search_say_how_to_set_one_up() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    for args in [&["search", "anything"][..], &["index"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .env(MODEL_ENV, repo.root().join("missing.mlpackage"))
            .current_dir(repo.root())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(stderr.contains("codeglance model"), "{stderr}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_model_with_a_broken_description_is_not_used_and_says_why() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let models = tempfile::tempdir().unwrap();
    let package = models.path().join("m.mlpackage");
    std::fs::create_dir(&package).unwrap();
    std::fs::write(models.path().join("tokenizer.json"), "{}").unwrap();
    std::fs::write(models.path().join("m.json"), "{\"id\": \"m\"}").unwrap();
    for args in [&["search", "anything"][..], &["index"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .env(MODEL_ENV, &package)
            .current_dir(repo.root())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(stderr.contains("is not a model description"), "{stderr}");
        // The model is there: telling them to download one would mislead.
        assert!(!stderr.contains("codeglance model"), "{stderr}");
    }
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn read_prints_a_definition_and_fails_on_no_name() {
    let repo = TempRepo::new();
    repo.write("src/cart.ts", "export class Cart {\n  add() {}\n}\n")
        .commit();
    let read = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .arg("read")
            .args(args)
            .current_dir(repo.root())
            .output()
            .unwrap()
    };
    let out = read(&["Cart.add", "--in", "src"]);
    assert!(out.status.success());
    assert_eq!(
        stdout(&out),
        "src/cart.ts:2-2  method  add  (in Cart)\n2\t  add() {}\n"
    );
    assert!(!read(&[" "]).status.success());
    assert!(!read(&[]).status.success(), "a name is required");
    let both = read(&["Cart", "Cart.add"]);
    assert_eq!(
        stdout(&both),
        "src/cart.ts:1-3  class  Cart\n1\texport class Cart {\n2\t  add() {}\n3\t}\n\n\
         src/cart.ts:2-2  method  add  (in Cart)\n2\t  add() {}\n"
    );
    let found = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["find", "Cart", "nothing"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert_eq!(
        stdout(&found),
        "src/cart.ts:1  class  Cart\n\nno definition of `nothing`\n"
    );
}

#[test]
fn review_maps_a_change_of_one_repository_and_leaves_documents_out() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n")
        .write("b.ts", "import { a } from './a';\na();\n")
        .write("guide.md", "# a\n")
        .commit();
    repo.write("a.ts", "export function a() { return 1; }\n")
        .write("guide.md", "# a\n\nmore\n");
    let review = |dir: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(["review", "--diff", "HEAD"])
            .current_dir(dir)
            .output()
            .unwrap()
    };
    let out = review(repo.root());
    assert!(out.status.success());
    assert!(
        stdout(&out).starts_with("a.ts\n  1-1  function  a\n    used   1: b.ts:2\n"),
        "{}",
        stdout(&out)
    );
    assert!(!stdout(&out).contains("guide.md"));

    let folder = tempfile::tempdir().unwrap();
    std::fs::rename(repo.root(), folder.path().join("a")).unwrap();
    let out = review(folder.path());
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("run it inside the repository"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The review on the command line is fitted like every other answer.
#[test]
fn review_cuts_a_long_line() {
    let name = "n".repeat(codeglance::fit::MAX_LINE_CHARS);
    let repo = TempRepo::new();
    repo.write("a.ts", &format!("export function {name}() {{}}\n"))
        .commit();
    repo.write(
        "a.ts",
        &format!("export function {name}() {{ return 1; }}\n"),
    );
    let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["review", "--diff", "HEAD"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    let line = stdout(&out).lines().nth(1).unwrap().to_owned();
    assert!(line.ends_with(" … 17 more"), "{line}");
}

/// `review --strict` in a repository where `class.ts` grew from the given
/// methods and deps: its exit code, stdout and stderr; and stdout without
/// `--strict`, whose exit code is always 0.
fn strict(methods: usize, deps: usize, fields: usize) -> (Option<i32>, String, String, String) {
    let repo = TempRepo::new();
    let parameters: Vec<String> = (0..deps).map(|n| format!("d{n}: D{n}")).collect();
    let fields: String = (0..fields).map(|n| format!("  f{n} = {n};\n")).collect();
    let methods: String = (0..methods).map(|n| format!("  m{n}() {{}}\n")).collect();
    let class = |body: &str| {
        format!(
            "export class Big {{\n{fields}  constructor({}) {{ {body} }}\n{methods}}}\n",
            parameters.join(", ")
        )
    };
    repo.write("class.ts", &class("")).commit();
    repo.write("class.ts", &class("return;"));
    let review = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(["review", "--diff", "HEAD"])
            .args(args)
            .current_dir(repo.root())
            .output()
            .unwrap()
    };
    let plain = review(&[]);
    assert!(plain.status.success(), "without --strict, always 0");
    let out = review(&["--strict"]);
    (
        out.status.code(),
        stdout(&out),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        stdout(&plain),
    )
}

/// At the limits `--strict` exits 0 and says nothing on stderr; past one
/// it exits 2 and names each limit on a line of its own; stdout is the
/// review either way.
#[test]
fn review_strict_exits_non_zero_past_a_limit_and_names_it() {
    use codeglance::review::{MANY_DEPS, MANY_FIELDS, MANY_METHODS};
    // The constructor is a method too.
    let (code, out, err, plain) = strict(MANY_METHODS - 1, MANY_DEPS, MANY_FIELDS);
    assert_eq!((code, err.as_str()), (Some(0), ""), "{out}");
    assert_eq!(out, plain);
    let (code, out, err, plain) = strict(MANY_METHODS, MANY_DEPS, MANY_FIELDS);
    assert_eq!(code, Some(2));
    assert_eq!(
        err,
        format!(
            "class.ts: Big has {} methods, past {MANY_METHODS}\n",
            MANY_METHODS + 1
        )
    );
    assert_eq!(out, plain, "stdout unchanged");
    let (code, _, err, _) = strict(0, MANY_DEPS + 1, MANY_FIELDS + 1);
    assert_eq!(code, Some(2));
    assert_eq!(
        err,
        format!(
            "class.ts: Big has {} fields, past {MANY_FIELDS}\n\
             class.ts: Big has {} deps, past {MANY_DEPS}\n",
            MANY_FIELDS + 1,
            MANY_DEPS + 1
        )
    );
}

#[test]
fn a_symbol_is_claimed_shown_and_released_with_its_file_and_a_bad_one_is_refused() {
    let repo = TempRepo::new();
    repo.write("src/cart.ts", "class Cart {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .env("HOME", home.path())
            // Run by Codex, a claim would carry its session.
            .env_remove("CODEX_THREAD_ID")
            .current_dir(repo.root())
            .output()
            .unwrap()
    };
    let claimed = run(&[
        "claim",
        "src/cart.ts#Cart.total",
        "--why",
        "totals",
        "--as",
        "codex",
    ]);
    assert!(
        stdout(&claimed).contains("Claimed src/cart.ts#Cart.total for 120 min"),
        "{}",
        stdout(&claimed)
    );
    let apart = run(&["claim", "src/cart.ts#Cart.add", "--as", "aider"]);
    assert!(!stdout(&apart).contains("claimed by"), "{}", stdout(&apart));
    let near = stdout(&run(&["claim", "src/cart.ts#Cart", "--as", "gemini"]));
    assert!(
        near.contains(
            "src/cart.ts#Cart is claimed by codex too; src/cart.ts#Cart is claimed by aider too"
        ),
        "a class holds its methods: {near}"
    );
    let seen = stdout(&run(&["board", "--as", "other"]));
    assert!(
        seen.contains("- src/cart.ts#Cart.total · codex · 2 h left · \"totals\""),
        "{seen}"
    );
    let bad = run(&["claim", "src/cart.ts#Cart total", "--as", "codex"]);
    assert!(!bad.status.success());
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("a symbol after `#`"),
        "{}",
        String::from_utf8_lossy(&bad.stderr)
    );
    assert!(
        run(&["release", "src/cart.ts", "--as", "codex"])
            .status
            .success()
    );
    let seen = stdout(&run(&["board", "--as", "other"]));
    assert!(
        !seen.contains("- src/cart.ts#Cart.total"),
        "the file's release ends its symbol's claim: {seen}"
    );
}

#[test]
fn the_board_commands_write_under_a_name_and_refuse_a_bad_one_or_no_home() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .env("HOME", home.path())
            // Run by Codex, a claim would carry its session.
            .env_remove("CODEX_THREAD_ID")
            .current_dir(repo.root())
            .output()
            .unwrap()
    };
    let claimed = run(&[
        "claim",
        "src/a.rs",
        "--why",
        "split",
        "--minutes",
        "5",
        "--as",
        "codex",
    ]);
    assert!(claimed.status.success());
    assert!(
        stdout(&claimed).starts_with("You are codex on this board.\nClaimed src/a.rs for 5 min"),
        "{}",
        stdout(&claimed)
    );
    assert!(
        run(&["note", "keep the lock", "--as", "codex"])
            .status
            .success()
    );
    let seen = stdout(&run(&["board", "--as", "gemini"]));
    assert!(
        seen.contains("- src/a.rs · codex · 5 min left · \"split\""),
        "{seen}"
    );
    assert!(seen.contains("· codex: keep the lock"), "{seen}");
    let own = stdout(&run(&["board", "--as", "codex"]));
    assert!(
        own.contains("Nothing new on the board."),
        "its own entries: {own}"
    );
    assert!(
        run(&["release", "src/a.rs", "--as", "codex"])
            .status
            .success()
    );
    assert!(!stdout(&run(&["board"])).contains("Claimed:"), "released");
    for bad in ["", "a\"b", &"x".repeat(41)] {
        assert!(
            !run(&["note", "n", "--as", bad]).status.success(),
            "{bad:?}"
        );
    }
    assert!(
        run(&["note", "n", "--as", &"x".repeat(40)])
            .status
            .success()
    );
    assert!(!run(&["claim", "/elsewhere/a.rs"]).status.success());
    let homeless = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["board"])
        .env_remove("HOME")
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(!homeless.status.success());
    assert!(String::from_utf8_lossy(&homeless.stderr).contains("set HOME"));
}

#[test]
fn find_and_file_read_java_and_single_file_components() {
    let repo = TempRepo::new();
    repo.write(
        "src/Cart.java",
        "package shop;\n\npublic class Cart {\n    public int total() { return 0; }\n}\n",
    )
    .write(
        "src/Cart.vue",
        "<template><p /></template>\n<script setup lang=\"ts\">\nexport function addLine(a: number) {\n  return a;\n}\n</script>\n",
    )
    .commit();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .current_dir(repo.root())
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        stdout(&out)
    };
    assert!(run(&["find", "Cart"]).contains("src/Cart.java:3  class  Cart"));
    assert!(run(&["find", "addLine"]).contains("src/Cart.vue:3"));
    let java = run(&["file", "src/Cart.java"]);
    assert!(java.contains("export method total L4-4"), "{java}");
    let vue = run(&["file", "src/Cart.vue"]);
    assert!(vue.contains("export function addLine L3-5"), "{vue}");
}

/// A path typed on the command line is relative to where it is typed, and
/// still refused past the root; `--repo` from elsewhere keeps it
/// relative to the root.
#[test]
fn a_command_s_paths_are_relative_to_the_current_directory() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function atRoot() {}\n")
        .write("sub/a.ts", "export function inSub() {}\n")
        .write("sub/only.ts", "export function only() {}\n")
        .commit();
    let home = tempfile::tempdir().unwrap();
    let run = |dir: &std::path::Path, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .env("HOME", home.path())
            .current_dir(dir)
            .output()
            .unwrap()
    };
    let sub = repo.root().join("sub");
    let said = |args: &[&str]| stdout(&run(&sub, args));
    assert!(said(&["file", "a.ts"]).contains("function inSub"));
    assert!(said(&["file", "only.ts"]).contains("function only"));
    assert!(said(&["file", "../a.ts"]).contains("function atRoot"));
    let out = run(&sub, &["file", "../../a.ts"]);
    assert!(!out.status.success(), "past the root is refused");
    assert!(String::from_utf8_lossy(&out.stderr).contains("outside the repository"));
    let map = said(&["map", "."]);
    assert!(
        map.starts_with("dir sub  2 files\n") && !map.contains("atRoot"),
        "{map}"
    );
    assert_eq!(
        said(&["find", "atRoot", "--in", "."]),
        "no definition of `atRoot`\n"
    );
    assert!(said(&["find", "inSub", "--in", "."]).contains("sub/a.ts"));
    assert!(said(&["claim", "only.ts#only", "--as", "codex"]).contains("sub/only.ts#only"));
    assert!(stdout(&run(repo.root(), &["file", "a.ts"])).contains("function atRoot"));
    let elsewhere = tempfile::tempdir().unwrap();
    let root = repo.root().to_str().unwrap();
    let from_elsewhere = stdout(&run(elsewhere.path(), &["--repo", root, "file", "a.ts"]));
    assert!(
        from_elsewhere.contains("function atRoot"),
        "{from_elsewhere}"
    );
}

/// What `codeglance agy-allow` prints for `args`, from a folder that is no
/// repository.
fn agy_allow(args: &[&str]) -> std::process::Output {
    let nowhere = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("agy-allow")
        .args(args)
        .current_dir(nowhere.path())
        .output()
        .unwrap()
}

#[test]
fn agy_allow_prints_the_read_only_tools_as_one_json_array_for_the_default_server() {
    let out = agy_allow(&[]);
    assert!(out.status.success());
    let rules: Vec<String> = serde_json::from_str(&stdout(&out)).unwrap();
    assert!(rules.contains(&"mcp(codeglance/review_diff)".to_owned()));
    assert!(!rules.iter().any(|rule| rule.contains("/claim)")));
    let named = agy_allow(&["--server", "cg_x"]);
    assert!(stdout(&named).contains("mcp(cg_x/dead_code)"));
}

#[test]
fn agy_allow_adds_the_boards_tools_only_when_asked() {
    let out = agy_allow(&["--board"]);
    assert!(out.status.success());
    let rules: Vec<String> = serde_json::from_str(&stdout(&out)).unwrap();
    for tool in ["board", "claim", "note", "release", "find_symbol"] {
        assert!(rules.contains(&format!("mcp(codeglance/{tool})")), "{tool}");
    }
    let plain: Vec<String> = serde_json::from_str(&stdout(&agy_allow(&[]))).unwrap();
    assert_eq!(rules.len(), plain.len() + 4);
    for tool in ["board", "note", "release"] {
        assert!(
            !plain.contains(&format!("mcp(codeglance/{tool})")),
            "{tool}"
        );
    }
    let named = agy_allow(&["--server", "cg_x", "--board"]);
    assert!(stdout(&named).contains("mcp(cg_x/board)"));
}

#[test]
fn agy_allow_refuses_a_server_name_that_would_break_the_rule() {
    let out = agy_allow(&["--server", "a\")"]);
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("server name"));
}

/// What `codeglance skill` prints with `args`, from a folder that is no
/// repository.
fn skill(args: &[&str]) -> std::process::Output {
    let nowhere = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("skill")
        .args(args)
        .current_dir(nowhere.path())
        .output()
        .unwrap()
}

#[test]
fn skill_prints_the_skill_file_byte_for_byte_from_a_folder_that_is_no_repository() {
    let out = skill(&[]);
    assert!(out.status.success());
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let file = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/skills/codeglance/SKILL.md"
    ))
    .unwrap();
    assert_eq!(stdout(&out), file);
}

#[test]
fn skill_output_starts_with_the_skill_front_matter() {
    let out = skill(&[]);
    assert!(stdout(&out).starts_with("---\nname: codeglance\n"));
}

#[test]
fn skill_refuses_an_extra_argument() {
    let out = skill(&["extra"]);
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
}

#[test]
fn a_claim_from_a_command_codex_runs_carries_codex_s_session_and_no_other_does() {
    const THREAD: &str = "01a280fc-a39e-72e1-9253-51bb094e2c6b";
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let claimed = |name: &str, vars: &[(&str, &str)]| {
        let home = tempfile::tempdir().unwrap();
        let run = |args: &[&str], vars: &[(&str, &str)]| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
            command
                .args(args)
                .env("HOME", home.path())
                .env_remove("CODEX_THREAD_ID")
                .env_remove("CLAUDECODE")
                .current_dir(repo.root());
            for (key, value) in vars {
                command.env(key, value);
            }
            command.output().unwrap()
        };
        assert!(
            run(&["claim", "src/a.rs", "--as", name], vars)
                .status
                .success()
        );
        stdout(&run(&["board", "--as", "other"], &[]))
    };
    let codex = claimed("codex-x", &[("CODEX_THREAD_ID", THREAD)]);
    assert!(
        codex.contains("- src/a.rs · codex-x · session 01a280fc ·"),
        "{codex}"
    );
    for (why, vars) in [
        ("no Codex", &[][..]),
        ("not plain", &[("CODEX_THREAD_ID", "../x")][..]),
        (
            "under Claude Code too",
            &[("CODEX_THREAD_ID", THREAD), ("CLAUDECODE", "1")][..],
        ),
    ] {
        let seen = claimed("aider", vars);
        assert!(seen.contains("- src/a.rs · aider ·"), "{why}: {seen}");
        assert!(!seen.contains("session"), "{why}: {seen}");
    }
}
