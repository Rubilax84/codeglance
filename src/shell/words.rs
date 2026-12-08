//! The words of a simple command and whether they are what the program gets.

/// The words of a simple command as the shell hands them to the program:
/// split at blanks outside quotes, quotes taken off, a backslash escaping
/// the next character outside single quotes. An expansion is kept as it
/// is written; `is_plain` tells whether there is one.
pub fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some('"'), '\\') if chars.peek().is_some_and(|n| "\"\\$`".contains(*n)) => {
                word.extend(chars.next());
            }
            (Some(_), _) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (None, '\\') => {
                word.extend(chars.next());
                started = true;
            }
            (None, _) if c.is_whitespace() => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            (None, _) => word.push(c),
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    words
}

/// No expansion and no redirection: what `words` gives is what the program
/// gets. A `$` or a backquote outside single quotes, or a redirection
/// (`<`, `>`) or a file name expansion (`*`, `?`, `[`, `~`) outside any,
/// is not plain.
pub fn is_plain(text: &str) -> bool {
    plain(text, false)
}

/// Plain but for the `*` and `?` of a glob, which the shell expands to the
/// files they match: with no quote anywhere, so every `*` and `?` is one.
pub fn is_plain_with_globs(text: &str) -> bool {
    !text.contains(['\'', '"']) && plain(text, true)
}

fn plain(text: &str, globs: bool) -> bool {
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some('\''), _) => {}
            (Some('"'), '\\') => {
                chars.next();
            }
            (_, '$' | '`') => return false,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '\\') => {
                chars.next();
            }
            (None, '*' | '?') if globs => {}
            (None, '<' | '>' | '*' | '?' | '[' | '~') => return false,
            (None, _) => {}
        }
    }
    quote.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str) -> Vec<String> {
        words(text)
    }

    #[test]
    fn words_are_split_at_blanks_outside_quotes_with_the_quotes_taken_off() {
        assert_eq!(
            split(r#"grep -rn "class Cart" 'fn total(' src/a\ b.ts"#),
            ["grep", "-rn", "class Cart", "fn total(", "src/a b.ts"]
        );
        assert_eq!(split(r#"a "" b"#), ["a", "", "b"], "an empty quoted word");
        assert_eq!(split(r#"a """#), ["a", ""], "last too");
        assert_eq!(
            split(r#""say \"hi\" \n" 'it\'s'"#),
            [r#"say "hi" \n"#, r"it\s"],
            "a backslash escapes in double quotes only before \" \\ $ `"
        );
        assert_eq!(split("  a\tb  "), ["a", "b"]);
    }

    #[test]
    fn plain_is_no_expansion_and_no_redirection() {
        for plain in [
            r#"grep -rn "class Cart" src"#,
            "grep 'a$' x",
            r"grep a\>b x",
            r#"grep "a\"b" x"#,
            r#"grep 'class [A-Z]*' "a?b" x\*"#,
        ] {
            assert!(is_plain(plain), "{plain}");
        }
        for not in [
            "grep $NAME x",
            r#"grep "$NAME" x"#,
            "grep `name` x",
            "grep a x > out",
            "grep a < in",
            "grep 'open",
            "cat src/*.ts",
            "cat a?.ts",
            "cat [ab].ts",
            "cat ~/a.ts",
        ] {
            assert!(!is_plain(not), "{not}");
        }
    }

    #[test]
    fn plain_with_globs_lets_only_the_globs_of_an_unquoted_command_through() {
        for text in [
            "cat src/*.ts",
            "cat a?.ts",
            "cat src/*.{ts,html}",
            "cat a.ts",
        ] {
            assert!(is_plain_with_globs(text), "{text}");
        }
        for text in [
            "cat 'src/*.ts'",
            "cat \"a b.ts\" *.ts",
            "cat $F/*.ts",
            "cat [ab].ts",
            "cat ~/*.ts",
            "cat *.ts > all",
        ] {
            assert!(!is_plain_with_globs(text), "{text}");
        }
        assert!(
            !is_plain("cat src/*.ts"),
            "plain alone still refuses a glob"
        );
    }
}
