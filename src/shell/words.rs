//! The words of a simple command and whether they are what the program gets.

/// The words of a simple command as the shell hands them to the program:
/// split at blanks outside quotes, quotes taken off, a backslash escaping
/// the next character outside single quotes. An expansion is kept as it
/// is written; `is_plain` tells whether there is one.
pub fn words(text: &str) -> Vec<String> {
    split(text, None)
}

/// `words`, with the variable `name` - `$name` or `${name}` outside single
/// quotes - replaced by `value`, as the shell expands it. Any other
/// expansion is kept as it is written.
pub fn words_expanding(text: &str, name: &str, value: &str) -> Vec<String> {
    split(text, Some(Variable { name, value }))
}

/// One variable whose value is known.
#[derive(Clone, Copy)]
struct Variable<'a> {
    name: &'a str,
    value: &'a str,
}

impl Variable<'_> {
    /// How many bytes of `after`, what follows a `$`, name the variable:
    /// `name` not followed by a character of a longer name, or `{name}`.
    fn spelled(&self, after: &str) -> Option<usize> {
        let braced = format!("{{{}}}", self.name);
        if after.starts_with(&braced) {
            return Some(braced.len());
        }
        let rest = after.strip_prefix(self.name)?;
        let longer = rest.starts_with(|c: char| c == '_' || c.is_ascii_alphanumeric());
        (!longer).then_some(self.name.len())
    }
}

fn split(text: &str, variable: Option<Variable>) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some('"'), '\\') if chars.peek().is_some_and(|(_, n)| "\"\\$`".contains(*n)) => {
                word.extend(chars.next().map(|(_, n)| n));
            }
            (None | Some('"'), '$') => match expands(variable, &text[at + 1..]) {
                Some((value, length)) => {
                    word.push_str(value);
                    let end = at + 1 + length;
                    while chars.next_if(|(next, _)| *next < end).is_some() {}
                }
                None => word.push(c),
            },
            (Some(_), _) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (None, '\\') => {
                word.extend(chars.next().map(|(_, n)| n));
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

/// The value of `variable` and how many bytes of `after` its name takes,
/// when `after` - what follows a `$` - names it.
fn expands<'a>(variable: Option<Variable<'a>>, after: &str) -> Option<(&'a str, usize)> {
    let variable = variable?;
    Some((variable.value, variable.spelled(after)?))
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
    fn the_one_known_variable_is_expanded_outside_single_quotes_only() {
        let pwd = |text: &str| words_expanding(text, "PWD", "/repo");
        assert_eq!(pwd("git -C $PWD"), ["git", "-C", "/repo"]);
        assert_eq!(pwd(r#""$PWD/a b.ts""#), ["/repo/a b.ts"]);
        assert_eq!(pwd(r#""${PWD}/a.ts""#), ["/repo/a.ts"]);
        assert_eq!(pwd("${PWD}x"), ["/repox"]);
        assert_eq!(pwd("'$PWD/a.ts'"), ["$PWD/a.ts"], "single quotes");
        assert_eq!(pwd(r"\$PWD"), ["$PWD"], "escaped");
        assert_eq!(pwd(r#""\$PWD""#), ["$PWD"], "escaped in double quotes");
        assert_eq!(pwd("$PWDX $PWD_A $HOME"), ["$PWDX", "$PWD_A", "$HOME"]);
        assert_eq!(pwd("$PWD-a ${PWD"), ["/repo-a", "${PWD"]);
        assert_eq!(pwd("é$PWD"), ["é/repo"], "after a character of two bytes");
        assert_eq!(words("$PWD"), ["$PWD"], "words expands nothing");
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
