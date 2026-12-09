//! Text that came from somewhere else - a file or folder name, a name in a
//! file, what another agent or a caller wrote - as an answer may show it.
//! A newline in a folder's name would start a line of the answer the model
//! reads as the tool's own; an escape would act on a terminal; a mark that
//! turns the text around would hide what follows. Each is replaced.

/// What stands for a character that would act on the reader.
pub const REPLACEMENT: char = '\u{FFFD}';
/// The most characters of what a caller sent that an answer repeats.
pub const ECHO_CHARS: usize = 200;
/// Ends what was cut short.
const CUT: char = '…';

/// `text` with every control character (C0 and C1, U+0085 among them),
/// line and paragraph separator and mark that turns the direction of the
/// text replaced.
pub fn shown(text: &str) -> String {
    text.chars()
        .map(|c| match acts(c) {
            true => REPLACEMENT,
            false => c,
        })
        .collect()
}

/// Whether `text` shows as it is: nothing in it `shown` would replace.
pub fn is_plain(text: &str) -> bool {
    !text.chars().any(acts)
}

/// What a caller sent, repeated in an answer: shown, and cut at
/// `ECHO_CHARS`, so a name of a hundred kilobytes costs no more than one.
pub fn echoed(text: &str) -> String {
    cut(text, ECHO_CHARS)
}

/// `text` shown, and cut at `chars` characters.
pub fn cut(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((at, _)) => format!("{}{CUT}", shown(&text[..at])),
        None => shown(text),
    }
}

fn acts(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}'
                | '\u{2029}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_that_acts_on_the_reader_is_replaced_and_text_is_kept() {
        for odd in [
            '\n', '\r', '\t', '\u{1b}', '\u{7}', '\u{0}', '\u{7f}', '\u{85}', '\u{9b}', '\u{2028}',
            '\u{2029}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202E}', '\u{2066}', '\u{2069}',
        ] {
            let text = format!("a{odd}b");
            assert_eq!(shown(&text), format!("a{REPLACEMENT}b"), "{:?}", odd);
            assert!(!is_plain(&text), "{:?}", odd);
        }
        let plain = "plain, ünïcode — fine/日本.ts";
        assert_eq!(shown(plain), plain);
        assert!(is_plain(plain));
        assert!(is_plain(""));
    }

    #[test]
    fn an_echo_is_shown_and_cut_at_its_limit() {
        assert_eq!(echoed("a\nb"), format!("a{REPLACEMENT}b"));
        let at_limit = "x".repeat(ECHO_CHARS);
        assert_eq!(echoed(&at_limit), at_limit);
        let long = format!("{}\n{}", "é".repeat(ECHO_CHARS), "y".repeat(100_000));
        assert_eq!(echoed(&long), format!("{}{CUT}", "é".repeat(ECHO_CHARS)));
    }

    #[test]
    fn a_cut_keeps_text_up_to_its_limit_and_marks_what_went() {
        assert_eq!(cut("abc", 3), "abc");
        assert_eq!(cut("abcd", 3), format!("abc{CUT}"));
        assert_eq!(cut("a\u{202E}bcd", 3), format!("a{REPLACEMENT}b{CUT}"));
    }
}
