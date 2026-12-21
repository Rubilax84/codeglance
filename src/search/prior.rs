//! What a chunk's path and size say about it before any question, as how
//! far below its fused score it ranks: tests, fixtures, mocks and stories
//! repeat the words of the code they exercise and crowd it out; a chunk of
//! a line or three (a constant, a type, a one-line constructor) is mostly
//! names, close to many questions and the answer to few, and crowded the
//! functions they asked about out of the top ten. Each ranks below the
//! rest unless it matches far better.

use crate::chunk::Span;

/// What a test loses, in standard deviations of the cosine.
pub const TEST_DEMOTION: f32 = 1.0;
/// A chunk up to this many lines is short.
pub const SHORT_CHUNK_LINES: usize = 3;
/// What a short chunk loses. At 2 it sank the constants and types a
/// question does ask for below longer code even when the cosine put them
/// first by up to two standard deviations (a size limit, a threshold, a
/// type alias; 48 of the evaluation set's 120 answers are a constant or a
/// type); at 1 a short chunk still ranks below code it about ties with
/// (#12).
pub const SHORT_DEMOTION: f32 = 1.0;

/// File name parts that mark a test, a test helper or a spec
/// (`orders.spec.ts`, `split-fixtures.spec-helper.ts`).
const TEST_INFIXES: &[&str] = &[".spec.", ".spec-", ".test.", ".test-", ".e2e.", ".cy."];
/// Whole file names that mark a test, by the convention of a language
/// whose tests sit beside the code: a prefix and a suffix around the name
/// of what is tested (`orders_test.go`, `test_orders.py`,
/// `OrdersTest.java`, `OrdersTests.cs`).
const TEST_NAMES: &[(&str, &str)] = &[
    ("", "_test.go"),
    ("test_", ".py"),
    ("", "_test.py"),
    ("", "Test.java"),
    ("", "Tests.java"),
    ("", "Test.cs"),
    ("", "Tests.cs"),
];
/// Directories whose files only test (`__tests__/`, `e2e/`, `fixtures/`).
const TEST_DIRS: &[&str] = &["__tests__", "e2e", "test", "tests", "testing"];

/// What a chunk at `span` loses before any question; `test` when its file
/// holds tests (`is_test`).
pub fn demotion(test: bool, span: &Span) -> f32 {
    let lines = span.end_line.saturating_sub(span.start_line) + 1;
    let short = lines <= SHORT_CHUNK_LINES;
    f32::from(u8::from(test)) * TEST_DEMOTION + f32::from(u8::from(short)) * SHORT_DEMOTION
}

/// Whether `path` holds tests or test data rather than the code itself.
pub fn is_test(path: &str) -> bool {
    let (dirs, file) = path.rsplit_once('/').unwrap_or(("", path));
    support(dirs, file) || test_path(dirs, file)
}

fn support(dirs: &str, file: &str) -> bool {
    file.contains(".stories.")
        || file.contains(".story.")
        || dirs
            .split('/')
            .any(|dir| matches!(dir, "__mocks__" | "fixture" | "fixtures" | "mock" | "mocks"))
}

/// A test file, excluding support data and stories even under tests/.
pub(super) fn test_source(path: &str) -> bool {
    let (dirs, file) = path.rsplit_once('/').unwrap_or(("", path));
    !support(dirs, file) && test_path(dirs, file)
}

fn test_path(dirs: &str, file: &str) -> bool {
    TEST_INFIXES.iter().any(|infix| file.contains(infix))
        || TEST_NAMES
            .iter()
            .any(|(prefix, suffix)| file.starts_with(prefix) && file.ends_with(suffix))
        || dirs.split('/').any(|dir| TEST_DIRS.contains(&dir))
}

// Read whole words before identifier splitting so testOrders and test_data
// remain ordinary symbol searches.
pub(super) fn asks_for_tests(query: &str) -> bool {
    let lower = query.to_lowercase();
    let mut words = lower
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .peekable();
    let mut previous = "";
    let mut excluded = false;
    let mut qualified = false;
    while let Some(word) = words.next() {
        if matches!(
            word,
            "unit" | "integration" | "regression" | "e2e" | "модульных" | "модульних"
        ) {
            qualified = true;
            continue;
        }
        if matches!(
            word,
            "tests" | "specs" | "тест" | "тесты" | "тести" | "тестов" | "тестів" | "тестах"
        ) || (word == "test" && (qualified || words.peek() == Some(&"for")))
        {
            // "helpers for tests" asks for helpers, "tests for helpers"
            // asks for tests. Respect the direction of the relationship.
            return !excluded;
        }
        excluded = (word == "for"
            && !matches!(previous, "look" | "search" | "looking" | "searching"))
            || matches!(
                word,
                "without"
                    | "exclude"
                    | "excluding"
                    | "no"
                    | "not"
                    | "без"
                    | "кроме"
                    | "крім"
                    | "не"
                    | "для"
            );
        previous = word;
        qualified = false;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::asks_for_tests;

    #[test]
    fn test_requests_use_whole_words_and_respect_exclusions() {
        for q in [
            "look for tests",
            "Unit test",
            "test for saveOrder",
            "Где тест?",
            "у тестах",
            "specs",
        ] {
            assert!(asks_for_tests(q), "{q}");
        }
        for q in [
            "helpers for tests",
            "данные для тестов",
            "tests_run",
            "runTests",
            "contest",
            "test connection",
            "без тестов",
            "без модульних тестів",
            "exclude unit tests",
        ] {
            assert!(!asks_for_tests(q), "{q}");
        }
    }
}

/// The head noun of a description can distinguish the data being sought
/// from the functions that use it. Ignore mentions later in the question.
pub(super) fn declaration_kinds(query: &str) -> &'static [&'static str] {
    let lower = query.to_ascii_lowercase();
    let mut words = lower
        .split_whitespace()
        .skip_while(|w| matches!(*w, "the" | "a" | "an"));
    let head = words.next().unwrap_or_default();
    let next = words.next().unwrap_or_default();
    match (head, next) {
        ("enum" | "enumeration", _) => &["enum", "class"],
        ("result" | "outcome", _)
            if lower
                .split_once(':')
                .is_some_and(|(_, list)| list.contains(" or ")) =>
        {
            &["enum"]
        }
        ("constant" | "minimum" | "maximum" | "threshold", _)
        | ("upper" | "lower", "bound" | "limit") => &["const", "static"],
        ("class" | "exception", _) => &["class"],
        ("interface" | "trait", _) => &["interface", "trait"],
        ("struct" | "structure" | "record", _) => &["struct", "type", "class"],
        ("function" | "method", _) => &["function", "method"],
        _ => &[],
    }
}

#[test]
fn the_requested_declaration_is_not_every_type_mentioned() {
    assert!(declaration_kinds("the maximum number of clients per pool").contains(&"const"));
    assert!(declaration_kinds("outcome of parsing: absent, invalid or valid").contains(&"enum"));
    assert!(declaration_kinds("result of parsing a config file").is_empty());
    assert!(declaration_kinds("check the upper bound on client count").is_empty());
}
