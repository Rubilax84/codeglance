//! A Bash command line as far as codeglance reads one: the simple commands
//! in it and whether a pipe feeds each, the words of one, and the program
//! it runs. Nothing is ever run, only read, so what cannot be followed
//! without running it (an expansion, a redirection) is told apart rather
//! than guessed.

/// The programs that search files for a pattern.
pub const GREPS: &[&str] = &["grep", "egrep", "fgrep", "rg", "ag"];
/// Words that run the next one: `time grep`, `sudo rg`.
const WRAPPERS: &[&str] = &["time", "sudo", "command", "exec", "nice"];

/// One simple command of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Whether a pipe feeds it, so it filters another command's output.
    pub piped: bool,
    pub text: String,
}

/// The simple commands of a command line; separators inside quotes are
/// text, and so is a here-document's body.
pub fn segments(command: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut piped = false;
    let mut quote: Option<char> = None;
    let mut documents: Vec<String> = Vec::new();
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        if quote.is_none() && c == '<' && chars.peek() == Some(&'<') {
            chars.next();
            if chars.peek() != Some(&'<') {
                documents.push(delimiter(&mut chars));
            }
            continue;
        }
        if quote.is_none() && c == '\n' && !documents.is_empty() {
            skip_bodies(&mut chars, std::mem::take(&mut documents));
        }
        match (quote, c) {
            (Some(open), _) if c == open => {
                quote = None;
                current.push(c);
            }
            (Some(_), _) => current.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                current.push(c);
            }
            (None, '|' | ';' | '&' | '\n' | '(' | ')') => {
                let doubled = matches!(c, '|' | '&') && chars.peek() == Some(&c);
                if doubled {
                    chars.next();
                }
                segments.push(Segment {
                    piped,
                    text: std::mem::take(&mut current),
                });
                piped = c == '|' && !doubled;
            }
            (None, _) => current.push(c),
        }
    }
    segments.push(Segment {
        piped,
        text: current,
    });
    segments
}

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
            (None, '<' | '>' | '*' | '?' | '[' | '~') => return false,
            (None, _) => {}
        }
    }
    quote.is_none()
}

/// The words from the program on: variable assignments (`LC_ALL=C`) and
/// wrappers (`time`, `sudo`) in front of it left out.
pub fn command(words: &[String]) -> &[String] {
    let assignments = words
        .iter()
        .take_while(|word| word.contains('=') && !word.starts_with('-'))
        .count();
    let rest = &words[assignments..];
    let wrapped = rest
        .iter()
        .take_while(|word| WRAPPERS.contains(&word.as_str()))
        .count();
    &rest[wrapped..]
}

/// `~/bin/rg` as `rg`.
pub fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// The word after `<<` or `<<-`, its quotes taken off.
fn delimiter(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    if chars.peek() == Some(&'-') {
        chars.next();
    }
    while chars.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
        chars.next();
    }
    let mut word = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || matches!(c, ';' | '|' | '&' | ')' | '<' | '>') {
            break;
        }
        chars.next();
        if c != '\'' && c != '"' {
            word.push(c);
        }
    }
    word
}

/// Past the bodies of `documents`, in order, each up to its delimiter line.
fn skip_bodies(chars: &mut std::iter::Peekable<std::str::Chars>, documents: Vec<String>) {
    for document in documents {
        loop {
            let line: String = chars.by_ref().take_while(|c| *c != '\n').collect();
            if line.trim() == document || chars.peek().is_none() {
                break;
            }
        }
    }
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
    fn the_command_starts_at_the_program() {
        let words = split("LC_ALL=C time sudo grep -e x=y");
        assert_eq!(command(&words), ["grep", "-e", "x=y"]);
        let words = split("--flag=1 grep");
        assert_eq!(command(&words), ["--flag=1", "grep"]);
        assert_eq!(program("/usr/bin/rg"), "rg");
    }

    #[test]
    fn a_line_is_cut_into_its_simple_commands_each_knowing_if_a_pipe_feeds_it() {
        let cut: Vec<(bool, String)> = segments("cd a && grep 'x|y' b | head -3; ls || echo (z)")
            .into_iter()
            .map(|s| (s.piped, s.text.trim().to_owned()))
            .collect();
        assert_eq!(
            cut,
            [
                (false, "cd a".to_owned()),
                (false, "grep 'x|y' b".to_owned()),
                (true, "head -3".to_owned()),
                (false, "ls".to_owned()),
                (false, "echo".to_owned()),
                (false, "z".to_owned()),
                (false, String::new()),
            ]
        );
    }
}
