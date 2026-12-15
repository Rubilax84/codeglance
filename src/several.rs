//! Several names in one lookup: `codeglance read A B C`, or `read_symbol`
//! and `find_symbol` given `"A B C"`. An agent that wants the definitions
//! of three names greps for all three in one pattern rather than make
//! three calls; this answers them in one call, each as it would be alone.
//!
//! One name is answered exactly as before. Among several, a name with no
//! definition (or whose lookup failed) is said in one line and the others
//! still answer; the answer stops at `MOST_NAMES` names and, at a name's
//! end, past `MOST_LINES` lines, naming the ones it left out.

use crate::shown::echoed;
use anyhow::{Result, bail};

/// The most names looked up in one call; the rest are named, not looked up.
pub const MOST_NAMES: usize = 8;
/// The most lines the answers of several names take together: a name's
/// answer that would go past it is left out, and so are those after it.
/// One answer of a name is at most three definitions of 120 lines.
pub const MOST_LINES: usize = 600;

/// One name's answer: its whole text, and the line said instead among
/// several when nothing of that name was found (with the line naming the
/// files not read, when there are any: the definition may be in one).
pub struct Answer {
    pub text: String,
    pub missing: Option<String>,
}

impl Answer {
    pub fn found(text: String) -> Answer {
        Answer {
            text,
            missing: None,
        }
    }
}

/// The names in `asked`, split at spaces and commas, each once, in order.
pub fn names(asked: &str) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for name in asked.split(|c: char| c.is_whitespace() || c == ',') {
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The answer to every name in `asked`, `one` answering each: one name's
/// own answer, or several joined by a blank line.
pub fn answer(asked: &str, mut one: impl FnMut(&str) -> Result<Answer>) -> Result<String> {
    let names = names(asked);
    match names.as_slice() {
        [] => bail!("give a name to look for"),
        [name] => Ok(one(name)?.text),
        _ => Ok(joined(&names, one)),
    }
}

fn joined(names: &[&str], mut one: impl FnMut(&str) -> Result<Answer>) -> String {
    let (looked, past_count) = names.split_at(names.len().min(MOST_NAMES));
    let mut blocks: Vec<String> = Vec::new();
    let mut lines = 0;
    let mut left: &[&str] = &[];
    for (at, name) in looked.iter().enumerate() {
        let block = match one(name) {
            Ok(Answer {
                missing: Some(line),
                ..
            }) => line,
            Ok(Answer { text, .. }) => text,
            Err(error) => format!("`{}`: {error}", echoed(name)),
        };
        let taken = block.lines().count();
        if !blocks.is_empty() && lines + taken > MOST_LINES {
            left = &looked[at..];
            break;
        }
        lines += taken;
        blocks.push(block);
    }
    if !left.is_empty() {
        blocks.push(format!(
            "… not shown, past {MOST_LINES} lines: {}: ask for them in another call",
            listed(left)
        ));
    }
    if !past_count.is_empty() {
        blocks.push(format!(
            "… not looked up, at most {MOST_NAMES} names a call: {}",
            listed(past_count)
        ));
    }
    blocks.join("\n\n")
}

/// `` `A`, `B` ``.
fn listed(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("`{}`", echoed(name)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    fn found(name: &str) -> Result<Answer> {
        Ok(Answer::found(format!("def {name}")))
    }

    #[test]
    fn names_split_at_spaces_and_commas_each_once() {
        assert_eq!(names(" A, B\tC  A,,Cart.add "), ["A", "B", "C", "Cart.add"]);
        assert!(names(" , ").is_empty());
    }

    #[test]
    fn no_name_is_an_error() {
        assert!(answer("  ", found).is_err());
    }

    #[test]
    fn one_name_is_its_own_answer_whole_and_its_error_stays_an_error() {
        let missing = |_: &str| {
            Ok(Answer {
                text: "no definition named exactly `X`; these start with it:\nXy".into(),
                missing: Some("short".into()),
            })
        };
        assert_eq!(
            answer("X", missing).unwrap(),
            "no definition named exactly `X`; these start with it:\nXy"
        );
        assert!(answer("X", |_| Err(anyhow!("bad target"))).is_err());
    }

    #[test]
    fn several_names_answer_each_and_a_missing_or_failed_one_in_a_line() {
        let text = answer("A Gone B Broken", |name| match name {
            "Gone" => Ok(Answer {
                text: "long\ntext".into(),
                missing: Some("no definition of `Gone`".into()),
            }),
            "Broken" => Err(anyhow!("unreadable")),
            name => found(name),
        })
        .unwrap();
        assert_eq!(
            text,
            "def A\n\nno definition of `Gone`\n\ndef B\n\n`Broken`: unreadable"
        );
    }

    #[test]
    fn past_the_most_names_the_rest_are_named_not_looked_up() {
        let asked: Vec<String> = (0..MOST_NAMES + 2).map(|n| format!("n{n}")).collect();
        let mut looked = 0;
        let text = answer(&asked.join(" "), |name| {
            looked += 1;
            found(name)
        })
        .unwrap();
        assert_eq!(looked, MOST_NAMES);
        assert!(
            text.ends_with(&format!(
                "… not looked up, at most {MOST_NAMES} names a call: `n8`, `n9`"
            )),
            "{text}"
        );
    }

    #[test]
    fn past_the_most_lines_the_names_left_are_named() {
        let half = "x\n".repeat(MOST_LINES / 2 - 2);
        let text = answer("A B C D", |name| match name {
            "D" => found(name),
            _ => Ok(Answer::found(format!("{name}\n{half}"))),
        })
        .unwrap();
        assert!(
            text.starts_with("A\n") && text.contains("\n\nB\n"),
            "{text}"
        );
        assert!(
            text.ends_with(&format!(
                "… not shown, past {MOST_LINES} lines: `C`, `D`: ask for them in another call"
            )),
            "{text}"
        );
    }

    #[test]
    fn a_first_answer_past_the_most_lines_is_still_shown() {
        let long = "x\n".repeat(MOST_LINES + 10);
        let text = answer("A B", |name| match name {
            "A" => Ok(Answer::found(long.clone())),
            name => found(name),
        })
        .unwrap();
        assert!(text.starts_with(&long), "the first answer whole");
        assert!(
            text.ends_with("`B`: ask for them in another call"),
            "{text}"
        );
    }
}
