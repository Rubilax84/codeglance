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

#[test]
fn recall_lists_shows_and_refuses_what_is_no_transcript() {
    let home = tempfile::tempdir().unwrap();
    let slug = home.path().join(".claude/projects/-repo");
    std::fs::create_dir_all(&slug).unwrap();
    let transcript = slug.join("s.jsonl");
    std::fs::write(
        &transcript,
        r#"{"type":"user","timestamp":"2026-12-03T09:00:00Z","message":{"content":"rotate the signing key"}}"#,
    )
    .unwrap();
    // HOME is the temp dir for every run, the refused one too: a guard
    // broken by a mutant must not embed into the real ~/.cache.
    let recall = |file: &std::path::Path, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .arg("recall")
            .args(args)
            .arg("--transcript")
            .arg(file)
            .env("HOME", home.path())
            .env_remove(MODEL_ENV)
            .current_dir(home.path())
            .output()
            .unwrap()
    };
    let run = |args: &[&str]| recall(&transcript, args);
    let listed = run(&["signing key"]);
    assert!(listed.status.success());
    let move_notice = "codeglance recall moves to envai recall in the next release \
                       (brew install rubilax84/tap/envai).\n";
    assert_eq!(String::from_utf8_lossy(&listed.stderr), move_notice);
    assert!(
        String::from_utf8_lossy(&listed.stdout)
            .starts_with("#1  2026-12-03 09:00  user  rotate the signing key")
    );
    let shown = run(&["--show", "1"]);
    assert!(shown.status.success());
    assert_eq!(String::from_utf8_lossy(&shown.stderr), move_notice);
    assert_eq!(
        String::from_utf8_lossy(&shown.stdout),
        "#1  2026-12-03 09:00  user\nrotate the signing key\n"
    );
    assert!(!run(&[]).status.success(), "a question or --show is needed");
    assert!(!run(&["key", "--show", "1"]).status.success(), "not both");
    let stray = home.path().join("stray.jsonl");
    std::fs::copy(&transcript, &stray).unwrap();
    let refused = recall(&stray, &["key"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("not a Claude Code transcript"));
}

/// A home with a project at `work/api` and sessions of it kept under
/// `config` (relative to the home), the newer one first.
struct Sessions {
    home: tempfile::TempDir,
    project: std::path::PathBuf,
}

impl Sessions {
    fn new(config: &str) -> Sessions {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        let project = root.join("work/api");
        std::fs::create_dir_all(project.join("src")).unwrap();
        let slug: String = project
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let folder = root.join(config).join("projects").join(slug);
        std::fs::create_dir_all(&folder).unwrap();
        let line = |text: &str| {
            format!(
                r#"{{"type":"user","timestamp":"2026-12-03T09:00:00Z","message":{{"content":"{text}"}}}}"#
            )
        };
        std::fs::write(
            folder.join("1d0older.jsonl"),
            line("rotate the signing key"),
        )
        .unwrap();
        let older = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
        std::fs::File::options()
            .write(true)
            .open(folder.join("1d0older.jsonl"))
            .unwrap()
            .set_modified(older)
            .unwrap();
        std::fs::write(folder.join("2d0newer.jsonl"), line("the signing key moved")).unwrap();
        Sessions { home, project }
    }

    /// `codeglance recall` with HOME the temp home and no model, run in
    /// `dir`, with `config` as CLAUDE_CONFIG_DIR (`None` leaves it unset).
    fn recall(
        &self,
        dir: &std::path::Path,
        config: Option<&str>,
        args: &[&str],
    ) -> std::process::Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
        command
            .arg("recall")
            .args(args)
            .env("HOME", self.home.path())
            .env_remove(MODEL_ENV)
            .env_remove("CLAUDE_CONFIG_DIR")
            .current_dir(dir);
        if let Some(config) = config {
            command.env("CLAUDE_CONFIG_DIR", config);
        }
        command.output().unwrap()
    }
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn recall_without_a_transcript_searches_the_sessions_of_the_project_it_runs_in() {
    let sessions = Sessions::new(".claude");
    let inside = sessions.project.join("src");
    for config in [None, Some("")] {
        let out = sessions.recall(&inside, config, &["signing key"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stderr),
            "codeglance recall moves to envai recall in the next release \
             (brew install rubilax84/tap/envai).\n"
        );
        let text = stdout(&out);
        let firsts: Vec<&str> = text.lines().take(2).collect();
        assert_eq!(
            firsts,
            [
                "2d0newer  #1  2026-12-03 09:00  user  the signing key moved",
                "1d0older  #1  2026-12-03 09:00  user  rotate the signing key",
            ],
            "unset or empty, CLAUDE_CONFIG_DIR leaves ~/.claude: {text}"
        );
        assert!(text.contains("2d0newer.jsonl"), "{text}");
    }
    // One session ranked whole, and the older one still found by its words.
    let newest = sessions.recall(&inside, None, &["signing key", "--sessions", "1"]);
    let text = stdout(&newest);
    let firsts: Vec<&str> = text.lines().take(2).collect();
    assert_eq!(
        firsts,
        [
            "2d0newer  #1  2026-12-03 09:00  user  the signing key moved",
            "1d0older  #1  2026-12-03 09:00  user  rotate the signing key",
        ],
        "{text}"
    );

    let elsewhere = sessions.home.path().to_path_buf();
    let repo = sessions.project.to_string_lossy().into_owned();
    let by_repo = sessions.recall(&elsewhere, None, &["--repo", &repo, "signing key"]);
    assert!(
        stdout(&by_repo).starts_with("2d0newer  #1"),
        "--repo, not the cwd"
    );
    let outside = sessions.recall(&elsewhere, None, &["signing key"]);
    assert!(!outside.status.success());
    assert!(String::from_utf8_lossy(&outside.stderr).contains("pass --transcript"));
}

#[test]
fn recall_takes_the_sessions_of_claude_config_dir_and_needs_one_of_it_or_home() {
    let sessions = Sessions::new(".claude-work");
    let config = sessions.home.path().join(".claude-work");
    let config = config.to_str().unwrap();
    let out = sessions.recall(&sessions.project, Some(config), &["signing key"]);
    assert!(stdout(&out).starts_with("2d0newer  #1"), "{}", stdout(&out));
    let default = sessions.recall(&sessions.project, None, &["signing key"]);
    assert!(!default.status.success(), "~/.claude has no sessions of it");

    let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
    let nowhere = command
        .args(["recall", "signing key"])
        .env_remove("HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove(MODEL_ENV)
        .current_dir(&sessions.project)
        .output()
        .unwrap();
    assert!(!nowhere.status.success());
    assert!(String::from_utf8_lossy(&nowhere.stderr).contains("set CLAUDE_CONFIG_DIR or HOME"));
}

#[test]
fn show_needs_a_transcript_and_a_count_of_sessions_needs_none() {
    let sessions = Sessions::new(".claude");
    let transcript = sessions.home.path().join("x.jsonl");
    let transcript = transcript.to_str().unwrap();
    for args in [
        &["--show", "1"][..],
        &["key", "--sessions", "2", "--transcript", transcript][..],
        &["key", "--sessions", "0"][..],
    ] {
        let out = sessions.recall(&sessions.project, None, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: a usage error");
    }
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
}

#[test]
fn review_maps_a_change_of_one_repository_and_leaves_documents_out() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n")
        .write("b.ts", "a();\n")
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
        stdout(&out).starts_with("a.ts\n  1-1  function  a\n    used   1: b.ts:1\n"),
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
fn the_board_commands_write_under_a_name_and_refuse_a_bad_one_or_no_home() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .env("HOME", home.path())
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
