use std::process::{Command, Output};

fn codeglance(dir: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .output()
        .unwrap()
}

#[test]
fn outside_every_repository_file_outlines_the_file_it_is_given() {
    let nowhere = tempfile::tempdir().unwrap();
    let dir = nowhere.path().canonicalize().unwrap();
    std::fs::create_dir(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.rs"), "fn a() {}\npub struct B;\n").unwrap();
    let wanted = "function a L1-1\nexport struct B L2-2\n2 lines\n";
    for path in ["src/a.rs", dir.join("src/a.rs").to_str().unwrap()] {
        let ran = codeglance(&dir, &["file", path]);
        assert!(ran.status.success(), "{path}: {ran:?}");
        assert_eq!(String::from_utf8_lossy(&ran.stdout), wanted, "{path}");
    }
}

#[test]
fn outside_every_repository_what_is_no_file_is_still_refused() {
    let nowhere = tempfile::tempdir().unwrap();
    let dir = nowhere.path().canonicalize().unwrap();
    std::fs::write(dir.join("a.rs"), "fn a() {}\n").unwrap();
    std::os::unix::fs::symlink(dir.join("a.rs"), dir.join("link.rs")).unwrap();
    for path in ["missing.rs", ".", "link.rs"] {
        let ran = codeglance(&dir, &["file", path]);
        assert!(!ran.status.success(), "{path}");
        assert!(
            String::from_utf8_lossy(&ran.stderr).contains("is not inside a git repository"),
            "{path}: {ran:?}"
        );
    }
}
