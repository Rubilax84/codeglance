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

/// The outline of a file alone is fitted like every other answer.
#[test]
fn outside_every_repository_a_long_line_of_the_outline_is_cut() {
    let nowhere = tempfile::tempdir().unwrap();
    let dir = nowhere.path().canonicalize().unwrap();
    let name = "n".repeat(codeglance::fit::MAX_LINE_CHARS);
    std::fs::write(dir.join("a.rs"), format!("fn {name}() {{}}\n")).unwrap();
    let ran = codeglance(&dir, &["file", "a.rs"]);
    let printed = String::from_utf8_lossy(&ran.stdout);
    let first = printed.lines().next().unwrap();
    assert!(first.ends_with(" … 14 more"), "{first}");
}

#[test]
fn a_type_s_line_counts_its_fields_methods_and_injects_across_its_impls() {
    let nowhere = tempfile::tempdir().unwrap();
    let dir = nowhere.path().canonicalize().unwrap();
    std::fs::write(
        dir.join("cart.rs"),
        "pub struct Cart {\n    items: Vec<u8>,\n    total: u64,\n}\n\
         impl Cart {\n    fn add(&self) {}\n    fn clear(&self) {}\n}\n\
         impl Display for Cart {\n    fn fmt(&self) {}\n}\n\
         struct Marker;\n\
         impl Send for Marker {}\n\
         mod inner {\n    struct Box {\n        a: u8,\n    }\n    impl Box {\n        fn new() {}\n    }\n}\n",
    )
    .unwrap();
    let ran = codeglance(&dir, &["file", "cart.rs"]);
    let text = String::from_utf8_lossy(&ran.stdout);
    for line in [
        "export struct Cart L1-4  2 fields, 3 methods\n",
        "impl Cart L5-8  2 methods\n",
        "impl Display for Cart L9-11  1 method\n",
        "struct Marker L12-12\n",
        "impl Send for Marker L13-13\n",
        "  struct Box L15-17  1 field, 1 method\n",
        "  impl Box L18-20  1 method\n",
    ] {
        assert!(text.contains(line), "{line:?} in:\n{text}");
    }
    std::fs::write(
        dir.join("page.ts"),
        "export class OrdersPage {\n  private http = inject(HttpClient);\n  count = 0;\n\
         constructor(private readonly api: ApiService) {}\n  load() {}\n}\n",
    )
    .unwrap();
    let ran = codeglance(&dir, &["file", "page.ts"]);
    let text = String::from_utf8_lossy(&ran.stdout);
    assert!(
        text.starts_with("export class OrdersPage L1-6  1 field, 2 methods, 2 injects\n"),
        "{text}"
    );
}
