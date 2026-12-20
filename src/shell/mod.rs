//! A Bash command line as far as codeglance reads one: the simple commands
//! in it and whether a pipe feeds each, the words of one, and the program
//! it runs. Nothing is ever run, only read, so what cannot be followed
//! without running it (an expansion, a redirection) is told apart rather
//! than guessed.

mod dirs;
pub(crate) mod grep;
pub(crate) mod pattern;
mod reads;
mod segments;
mod words;

pub use dirs::{CD, is_cd, located};
pub use reads::{CAT, FileRead, WordsOf, only_reads, plain_words, reads_of, segment_reads};
pub use segments::{Scope, Segment, segments};
pub use words::{is_plain, is_plain_with_globs, words, words_expanding};

/// The programs that search files for a pattern.
pub const GREPS: &[&str] = &["grep", "egrep", "fgrep", "rg", "ag"];
/// Words that run the next one: `time grep`, `sudo rg`.
const WRAPPERS: &[&str] = &["time", "sudo", "command", "exec", "nice"];

/// Redirections of the errors, so common after a command that they should
/// not stop the reading; they change nothing of what it prints.
const ERRORS_REDIRECTED: &[&str] = &["2>/dev/null", "2>&1"];

/// The command with the redirections of its errors taken out.
pub fn without_error_redirections(command: &str) -> String {
    ERRORS_REDIRECTED
        .iter()
        .fold(command.to_owned(), |text, redirection| {
            text.replace(redirection, " ")
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_starts_at_the_program() {
        let line = words("LC_ALL=C time sudo grep -e x=y");
        assert_eq!(command(&line), ["grep", "-e", "x=y"]);
        let line = words("--flag=1 grep");
        assert_eq!(command(&line), ["--flag=1", "grep"]);
        assert_eq!(program("/usr/bin/rg"), "rg");
    }
}
