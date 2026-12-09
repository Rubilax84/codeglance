//! Every answer cut to a size a context can take, where it leaves the tool
//! (the MCP reply, the command's output), whichever tool made it: a line
//! of a minified file or a generated name is cut, and the whole answer is
//! cut in bytes, past the line count `render` already keeps to.

/// A line of an answer is at most this many characters, then `… N more`.
pub const MAX_LINE_CHARS: usize = 400;
/// An answer is at most this many bytes, then a line saying what is left.
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// `answer` with each line cut at `MAX_LINE_CHARS` and the whole cut at
/// `MAX_ANSWER_BYTES`, on a line's end, each cut saying how much it left.
pub fn fit(answer: &str) -> String {
    let mut fitted = String::with_capacity(answer.len().min(MAX_ANSWER_BYTES));
    let mut lines = answer.split('\n').map(line);
    for (n, line) in lines.by_ref().enumerate() {
        let newline = usize::from(n > 0);
        if fitted.len() + newline + line.len() > MAX_ANSWER_BYTES {
            let left = answer.split('\n').count() - n;
            if newline > 0 {
                fitted.push('\n');
            }
            fitted.push_str(&format!(
                "… {left} more lines past {MAX_ANSWER_BYTES} bytes (narrow the path)"
            ));
            return fitted;
        }
        if newline > 0 {
            fitted.push('\n');
        }
        fitted.push_str(&line);
    }
    fitted
}

/// `line` cut at `MAX_LINE_CHARS`, saying how many characters it left.
fn line(line: &str) -> std::borrow::Cow<'_, str> {
    match line.char_indices().nth(MAX_LINE_CHARS) {
        None => line.into(),
        Some((at, _)) => {
            let left = line[at..].chars().count();
            format!("{} … {left} more", &line[..at]).into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_answer_is_left_as_it_is() {
        let answer = format!("a\n\n{}\nb", "é".repeat(MAX_LINE_CHARS));
        assert_eq!(fit(&answer), answer);
        assert_eq!(fit(""), "");
    }

    #[test]
    fn a_long_line_is_cut_on_a_character_and_says_how_many_it_left() {
        let long = format!("{}{}", "é".repeat(MAX_LINE_CHARS), "ü".repeat(7));
        let fitted = fit(&format!("first\n{long}\nlast"));
        let expected = format!("first\n{} … 7 more\nlast", "é".repeat(MAX_LINE_CHARS));
        assert_eq!(fitted, expected);
    }

    #[test]
    fn a_long_answer_is_cut_on_a_line_s_end_and_says_how_many_lines_it_left() {
        let line = "y".repeat(99);
        let lines = MAX_ANSWER_BYTES / 100 + 10;
        let answer = vec![line.as_str(); lines].join("\n");
        let fitted = fit(&answer);
        assert!(fitted.len() <= MAX_ANSWER_BYTES + 100, "{}", fitted.len());
        let kept = MAX_ANSWER_BYTES / 100;
        let (body, tail) = fitted.rsplit_once('\n').unwrap();
        assert_eq!(body, vec![line.as_str(); kept].join("\n"));
        assert_eq!(
            tail,
            format!(
                "… {} more lines past {MAX_ANSWER_BYTES} bytes (narrow the path)",
                lines - kept
            )
        );
    }

    #[test]
    fn an_answer_of_exactly_the_most_bytes_is_whole_and_one_more_is_cut() {
        let line = "z".repeat(99);
        let kept = MAX_ANSWER_BYTES / 100;
        let last = "w".repeat(MAX_ANSWER_BYTES - kept * 100);
        let mut lines = vec![line.as_str(); kept];
        lines.push(&last);
        let whole = lines.join("\n");
        assert_eq!(whole.len(), MAX_ANSWER_BYTES);
        assert_eq!(fit(&whole), whole);
        let over = format!("{whole}w");
        let fitted = fit(&over);
        assert!(fitted.ends_with("\n… 1 more lines past 65536 bytes (narrow the path)"));
        assert!(fitted.starts_with(&lines[..kept].join("\n")));
    }
}
