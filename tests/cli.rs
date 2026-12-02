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
