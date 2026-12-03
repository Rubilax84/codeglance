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
        assert!(stderr.contains("scripts/coreml/README.md"), "{stderr}");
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
    assert!(
        String::from_utf8_lossy(&listed.stdout)
            .starts_with("#1  2026-12-03 09:00  user  rotate the signing key")
    );
    let shown = run(&["--show", "1"]);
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
