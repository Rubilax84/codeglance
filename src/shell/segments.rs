//! The simple commands of a line and where each runs.

/// One simple command of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Whether a pipe feeds it, so it filters another command's output.
    pub piped: bool,
    pub text: String,
    pub scope: Scope,
}

/// Where a simple command runs, for what it prints and where its `cd` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The line itself: what it prints is shown, its `cd` moves what follows.
    Line,
    /// Inside `( ... )`: what it prints is shown, its `cd` ends at `)`.
    Subshell,
    /// Inside `$( ... )`, `<( ... )` or `>( ... )`: what it prints is taken
    /// by the command around it, not shown.
    Captured,
}

/// The characters that make the `(` after them a substitution.
const SUBSTITUTIONS: &[char] = &['$', '<', '>'];

/// The simple commands of a command line; separators inside quotes are
/// text, and so is a here-document's body.
pub fn segments(command: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut piped = false;
    let mut quote: Option<char> = None;
    let mut documents: Vec<String> = Vec::new();
    // For each `(` still open, whether it opened a substitution.
    let mut open: Vec<bool> = Vec::new();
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
                let substitution = current.ends_with(SUBSTITUTIONS);
                segments.push(Segment {
                    piped,
                    text: std::mem::take(&mut current),
                    scope: scope(&open),
                });
                match c {
                    '(' => open.push(substitution),
                    ')' => {
                        open.pop();
                    }
                    _ => {}
                }
                piped = c == '|' && !doubled;
            }
            (None, _) => current.push(c),
        }
    }
    segments.push(Segment {
        piped,
        text: current,
        scope: scope(&open),
    });
    segments
}

/// The scope inside the parentheses still `open`.
fn scope(open: &[bool]) -> Scope {
    match (open.contains(&true), open.is_empty()) {
        (true, _) => Scope::Captured,
        (false, true) => Scope::Line,
        (false, false) => Scope::Subshell,
    }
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

    #[test]
    fn a_segment_knows_whether_its_output_is_shown_and_its_cd_stays() {
        let scopes: Vec<(String, Scope)> = segments("a; (b; c $(d | e) <(f)) && g >(h)")
            .into_iter()
            .filter(|segment| !segment.text.trim().is_empty())
            .map(|segment| (segment.text.trim().to_owned(), segment.scope))
            .collect();
        let want = [
            ("a", Scope::Line),
            ("b", Scope::Subshell),
            ("c $", Scope::Subshell),
            ("d", Scope::Captured),
            ("e", Scope::Captured),
            ("<", Scope::Subshell),
            ("f", Scope::Captured),
            ("g >", Scope::Line),
            ("h", Scope::Captured),
        ];
        let want: Vec<(String, Scope)> = want
            .iter()
            .map(|(text, scope)| (text.to_string(), *scope))
            .collect();
        assert_eq!(scopes, want);
        assert_eq!(
            segments(r#"echo "$(grep x)" '(a)'"#)
                .iter()
                .map(|segment| segment.scope)
                .collect::<Vec<_>>(),
            [Scope::Line],
            "parentheses in quotes are text"
        );
    }
}
