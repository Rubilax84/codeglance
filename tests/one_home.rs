//! One public home: the crate's `repository` (what crates.io links to) is
//! the homepage the Homebrew formula names, while the formula's download
//! stays on GitLab's releases.

#[test]
fn the_crate_and_the_formula_name_one_home() {
    let home = env!("CARGO_PKG_REPOSITORY");
    assert_eq!(home, "https://github.com/Rubilax84/codeglance");
    let script =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/formula.sh"))
            .unwrap();
    assert!(script.contains(&format!("homepage \"{home}\"")), "{script}");
    assert!(
        script.contains("url \"https://gitlab.com/dryaglin.andrei/codeglance/-/releases/"),
        "{script}"
    );
}
