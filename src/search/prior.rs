//! What a path says about a chunk before any question: tests, fixtures,
//! mocks and stories repeat the words of the code they exercise and crowd
//! it out, so they rank below it unless they match far better.

/// File name parts that mark a test, a test helper or a story
/// (`orders.spec.ts`, `split-fixtures.spec-helper.ts`).
const TEST_INFIXES: &[&str] = &[
    ".spec.",
    ".spec-",
    ".test.",
    ".test-",
    ".e2e.",
    ".stories.",
    ".story.",
    ".cy.",
];
/// Directories whose files only test (`__tests__/`, `e2e/`, `fixtures/`).
const TEST_DIRS: &[&str] = &[
    "__tests__",
    "__mocks__",
    "e2e",
    "test",
    "tests",
    "testing",
    "fixture",
    "fixtures",
    "mock",
    "mocks",
];

/// Whether `path` holds tests or test data rather than the code itself.
pub fn is_test(path: &str) -> bool {
    let (dirs, file) = path.rsplit_once('/').unwrap_or(("", path));
    TEST_INFIXES.iter().any(|infix| file.contains(infix))
        || dirs.split('/').any(|dir| TEST_DIRS.contains(&dir))
}
