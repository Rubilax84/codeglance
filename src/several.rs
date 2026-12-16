//! Several names in one lookup: `codeglance read A B C`, or `read_symbol`
//! and `find_symbol` given `names: ["A", "B", "C"]`. An agent that wants the definitions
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

/// What a name came to, for a script: the exit status of `find`, `read`
/// and `uses`. Declared worst last, so the worst of several is the largest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// Exactly one definition answered.
    Answered,
    /// No definition of that name.
    Missing,
    /// More than one definition has the name: all are listed, none chosen.
    Ambiguous,
    /// Among several names, the lookup of one failed: said in its line,
    /// an error as a lone name's failure is.
    Failed,
}

/// The exit status of an answer.
pub const EXIT_ANSWERED: i32 = 0;
/// The exit status when a name has several definitions.
pub const EXIT_AMBIGUOUS: i32 = 3;
/// The exit status when a name has none.
pub const EXIT_MISSING: i32 = 4;
/// The exit status of an error, as of any command that fails.
pub const EXIT_FAILED: i32 = 1;

impl Status {
    pub fn exit_code(self) -> i32 {
        match self {
            Status::Answered => EXIT_ANSWERED,
            Status::Ambiguous => EXIT_AMBIGUOUS,
            Status::Missing => EXIT_MISSING,
            Status::Failed => EXIT_FAILED,
        }
    }

    /// The status of a definition count: none, one or several.
    pub fn of_count(definitions: usize) -> Status {
        match definitions {
            0 => Status::Missing,
            1 => Status::Answered,
            _ => Status::Ambiguous,
        }
    }
}

/// What a lookup of one or several names says, and its status: the worst of
/// the names', a failed one before an ambiguous one before a missing one, so
/// 0 means every name was answered by one definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    pub text: String,
    pub status: Status,
}

/// One name's answer: its whole text, and the line said instead among
/// several when nothing of that name was found (with the line naming the
/// files not read, when there are any: the definition may be in one).
pub struct Answer {
    pub text: String,
    pub missing: Option<String>,
    pub status: Status,
}

impl Answer {
    pub fn found(text: String) -> Answer {
        Answer::with(text, Status::Answered)
    }

    pub fn with(text: String, status: Status) -> Answer {
        Answer {
            text,
            missing: None,
            status,
        }
    }
}

/// The names a lookup is about, each once, in order, none empty. A list's
/// element is one name whole: a Rust `impl` block is named `Embedder for
/// CoreMl`, and splitting it at its spaces would look up three names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names(Vec<String>);

impl Names {
    /// Each of `given` one name, trimmed and kept whole: an MCP `names`
    /// array, a `name` list, the CLI's arguments.
    pub fn whole<S: AsRef<str>>(given: impl IntoIterator<Item = S>) -> Names {
        let mut names: Vec<String> = Vec::new();
        for name in given {
            let name = name.as_ref().trim();
            if !name.is_empty() && !names.iter().any(|kept| kept == name) {
                names.push(name.to_string());
            }
        }
        Names(names)
    }

    /// The names in `text`, split at spaces and commas: the older `name`
    /// string, which says several names in one string.
    pub fn split(text: &str) -> Names {
        Names::whole(text.split(|c: char| c.is_whitespace() || c == ','))
    }

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

/// A string is the older form: several names split at spaces and commas.
impl From<&str> for Names {
    fn from(text: &str) -> Names {
        Names::split(text)
    }
}

/// A list holds one name an element, each whole.
impl From<Vec<String>> for Names {
    fn from(given: Vec<String>) -> Names {
        Names::whole(given)
    }
}

/// The answer to every name in `asked`, `one` answering each: one name's
/// own answer, or several joined by a blank line.
pub fn answer(asked: &Names, mut one: impl FnMut(&str) -> Result<Answer>) -> Result<Answered> {
    let names: Vec<&str> = asked.as_slice().iter().map(String::as_str).collect();
    match names.as_slice() {
        [] => bail!("give a name to look for"),
        [name] => {
            let Answer { text, status, .. } = one(name)?;
            Ok(Answered { text, status })
        }
        _ => Ok(joined(&names, one)),
    }
}

fn joined(names: &[&str], mut one: impl FnMut(&str) -> Result<Answer>) -> Answered {
    let (looked, past_count) = names.split_at(names.len().min(MOST_NAMES));
    let mut blocks: Vec<String> = Vec::new();
    let mut lines = 0;
    let mut left: &[&str] = &[];
    let mut status = Status::Answered;
    for (at, name) in looked.iter().enumerate() {
        let (block, named) = match one(name) {
            Ok(Answer {
                missing: Some(line),
                status,
                ..
            }) => (line, status),
            Ok(Answer { text, status, .. }) => (text, status),
            Err(error) => (format!("`{}`: {error}", echoed(name)), Status::Failed),
        };
        let taken = block.lines().count();
        status = status.max(named);
        if !blocks.is_empty() && lines + taken > MOST_LINES {
            left = &looked[at..];
            break;
        }
        lines += taken;
        blocks.push(block);
    }
    if !left.is_empty() {
        // Names whose answers were left out were not answered either.
        status = status.max(Status::Missing);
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
        // A name not looked up is not answered.
        status = status.max(Status::Missing);
    }
    Answered {
        text: blocks.join("\n\n"),
        status,
    }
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

    fn answer(asked: &str, one: impl FnMut(&str) -> Result<Answer>) -> Result<Answered> {
        super::answer(&Names::split(asked), one)
    }

    #[test]
    fn a_string_splits_at_spaces_and_commas_each_once() {
        assert_eq!(
            Names::split(" A, B\tC  A,,Cart.add ").as_slice(),
            ["A", "B", "C", "Cart.add"]
        );
        assert!(Names::split(" , ").as_slice().is_empty());
        assert_eq!(Names::from("A B"), Names::split("A B"));
    }

    #[test]
    fn a_list_keeps_each_element_whole_trimmed_and_once() {
        let given = vec![
            " Embedder for CoreMl ".to_string(),
            "Cart.add".into(),
            "".into(),
            "Embedder for CoreMl".into(),
        ];
        let names = Names::from(given);
        assert_eq!(names.as_slice(), ["Embedder for CoreMl", "Cart.add"]);
    }

    #[test]
    fn an_element_with_spaces_is_looked_up_once_whole() {
        let mut looked = Vec::new();
        let text = super::answer(&Names::whole(["Embedder for CoreMl"]), |name| {
            looked.push(name.to_string());
            found(name)
        })
        .unwrap()
        .text;
        assert_eq!(looked, ["Embedder for CoreMl"]);
        assert_eq!(text, "def Embedder for CoreMl");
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
                status: Status::Missing,
            })
        };
        assert_eq!(
            answer("X", missing).unwrap().text,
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
                status: Status::Missing,
            }),
            "Broken" => Err(anyhow!("unreadable")),
            name => found(name),
        })
        .unwrap()
        .text;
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
        .unwrap()
        .text;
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
        .unwrap()
        .text;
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
        .unwrap()
        .text;
        assert!(text.starts_with(&long), "the first answer whole");
        assert!(
            text.ends_with("`B`: ask for them in another call"),
            "{text}"
        );
    }

    fn said(status: Status) -> Result<Answer> {
        Ok(Answer::with("text".into(), status))
    }

    fn status_of(asked: &str, per_name: &[(&str, Status)]) -> Status {
        answer(asked, |name| {
            let (_, status) = per_name.iter().find(|(n, _)| *n == name).unwrap();
            said(*status)
        })
        .unwrap()
        .status
    }

    #[test]
    fn the_exit_codes_are_0_for_an_answer_3_for_an_ambiguous_name_4_for_none_1_for_an_error() {
        assert_eq!(Status::Answered.exit_code(), 0);
        assert_eq!(Status::Ambiguous.exit_code(), 3);
        assert_eq!(Status::Missing.exit_code(), 4);
        assert_eq!(Status::Failed.exit_code(), 1);
        assert_eq!(Status::of_count(0), Status::Missing);
        assert_eq!(Status::of_count(1), Status::Answered);
        assert_eq!(Status::of_count(2), Status::Ambiguous);
    }

    #[test]
    fn one_name_is_its_own_status() {
        for status in [Status::Answered, Status::Missing, Status::Ambiguous] {
            assert_eq!(status_of("A", &[("A", status)]), status);
        }
    }

    #[test]
    fn several_names_come_to_the_worst_status_ambiguous_before_missing() {
        use Status::*;
        let of = |a, b, c| status_of("A B C", &[("A", a), ("B", b), ("C", c)]);
        assert_eq!(of(Answered, Answered, Answered), Answered);
        assert_eq!(of(Answered, Missing, Answered), Missing);
        assert_eq!(of(Missing, Missing, Missing), Missing);
        assert_eq!(of(Answered, Ambiguous, Answered), Ambiguous);
        assert_eq!(of(Missing, Ambiguous, Answered), Ambiguous);
    }

    #[test]
    fn a_failed_lookup_or_a_name_not_looked_up_is_not_an_answer() {
        let failed = answer("A B", |name| match name {
            "B" => Err(anyhow!("unreadable")),
            _ => said(Status::Answered),
        })
        .unwrap();
        assert_eq!(failed.status, Status::Failed);
        let asked: Vec<String> = (0..MOST_NAMES + 1).map(|n| format!("n{n}")).collect();
        let past = answer(&asked.join(" "), |_| said(Status::Answered)).unwrap();
        assert_eq!(
            past.status,
            Status::Missing,
            "the ninth name was not looked up"
        );
    }

    #[test]
    fn a_failed_lookup_among_found_names_is_an_error_whatever_the_others_are() {
        use Status::*;
        for others in [Answered, Missing, Ambiguous] {
            let answered = answer("A B C", |name| match name {
                "B" => Err(anyhow!("unreadable")),
                _ => said(others),
            })
            .unwrap();
            assert_eq!(answered.status, Failed, "{others:?}");
            assert_eq!(answered.status.exit_code(), 1, "{others:?}");
            assert!(
                answered.text.contains("`B`: unreadable"),
                "{}",
                answered.text
            );
        }
    }

    #[test]
    fn answered_names_left_out_past_the_most_lines_are_not_an_answer() {
        let half = "x\n".repeat(MOST_LINES / 2 - 2);
        let left = answer("A B C", |name| Ok(Answer::found(format!("{name}\n{half}")))).unwrap();
        assert!(left.text.contains("not shown"), "{}", left.text);
        assert_eq!(left.status, Status::Missing);
    }

    #[test]
    fn a_name_left_out_past_the_most_lines_is_not_an_answer_but_keeps_its_ambiguity() {
        let half = "x\n".repeat(MOST_LINES / 2 - 2);
        let left = answer("A B C", |name| {
            let status = if name == "C" {
                Status::Ambiguous
            } else {
                Status::Answered
            };
            Ok(Answer::with(format!("{name}\n{half}"), status))
        })
        .unwrap();
        assert!(left.text.contains("not shown"), "{}", left.text);
        assert_eq!(left.status, Status::Ambiguous);
    }
}
