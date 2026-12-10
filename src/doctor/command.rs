//! The words of a hook's command as the shell an agent runs it in reads
//! them, as far as envai writes them: single quotes, and the guard in front
//! of the program that makes a program being replaced no error. Read as
//! text, never run.

/// What the guard says before the program it tests.
const GUARD_TEST: &str = "command -v ";
/// What follows the tested program, up to the program run.
const GUARD_QUIET: &str = " >/dev/null 2>&1 || exit 0; exec ";

/// The words of `command`, single quotes taken out and a backslash outside
/// them keeping the next character (`'\''` is a quote). Nothing else a
/// shell reads is looked at.
pub fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('\'', _) => {
                quoted = !quoted;
                word.get_or_insert_with(String::new);
            }
            ('\\', false) => word.get_or_insert_with(String::new).extend(chars.next()),
            (c, false) if c.is_whitespace() => words.extend(word.take()),
            (c, _) => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    words
}

/// What the guard runs, or `command` where it has none. A guard counts
/// only when it tests the very text it then runs, so a wrapper that
/// merely has an `exec` in it stays a wrapper.
pub fn unguarded(command: &str) -> &str {
    let command = command.trim();
    let guarded = command
        .strip_prefix(GUARD_TEST)
        .and_then(|rest| rest.split_once(GUARD_QUIET))
        .and_then(|(tested, run)| run.strip_prefix(tested).map(|_| run));
    guarded.unwrap_or(command)
}

/// The program `command` starts: its first word, behind the guard or not.
pub fn program_of(command: &str) -> String {
    words(unguarded(command))
        .into_iter()
        .next()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_hold_a_word_together_and_a_quote_inside_is_kept() {
        assert_eq!(words("a  b"), ["a", "b"]);
        assert_eq!(words("'/a b/c' hook"), ["/a b/c", "hook"]);
        assert_eq!(words(r"'/it'\''s/c' hook"), ["/it's/c", "hook"]);
        assert_eq!(words("''"), [""]);
        assert!(words("  ").is_empty());
    }

    #[test]
    fn a_guard_counts_only_when_it_tests_the_program_it_runs() {
        let guard = |tested: &str, run: &str| {
            format!("command -v {tested} >/dev/null 2>&1 || exit 0; exec {run} hook")
        };
        assert_eq!(unguarded(&guard("/x/c", "/x/c")), "/x/c hook");
        assert_eq!(unguarded(&guard("'/a b/c'", "'/a b/c'")), "'/a b/c' hook");
        assert_eq!(program_of(&guard("'/a b/c'", "'/a b/c'")), "/a b/c");
        for other in [guard("/x/c", "/y/c"), "exec /x/c hook".to_owned()] {
            assert_eq!(unguarded(&other), other);
        }
        assert_eq!(program_of("codeglance hook"), "codeglance");
        assert_eq!(program_of("envai run -- codeglance hook"), "envai");
        assert_eq!(program_of(""), "");
    }
}
