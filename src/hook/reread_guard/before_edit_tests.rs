//! The reads an Edit needs: Claude Code lets the Edit tool change a file
//! only after this context viewed it in a way it counts, and refuses it
//! otherwise; the agent then reads the lines it edits. A read the guard
//! keeps but Claude Code does not count holds no refusal of the Read tool,
//! and a range of a few lines is never refused.

use super::judge::NARROW_LINES;
use super::record::{Record, Stamp};
use super::tests::{Session, read_of};
use serde_json::json;
use std::path::PathBuf;

#[test]
fn a_view_claude_code_does_not_count_for_an_edit_holds_no_read() {
    let session = Session::new();
    let file = session.file("a.rs", 100);
    session.file("b.rs", 10);
    let views = ["cat a.rs b.rs", "cd . && cat a.rs", "cat a.rs 2>/dev/null"];
    for (at, view) in views.into_iter().enumerate() {
        session.bash(view);
        let offset = 20 + at as u64;
        assert!(
            session.pre("Read", read_of(&file, offset, 40)).is_none(),
            "{view}"
        );
        let again = json!({"command": format!("sed -n {offset},{}p a.rs", offset + 39)});
        assert!(
            session.pre("Bash", again).is_some(),
            "{view}: printed again"
        );
    }
}

#[test]
fn a_view_claude_code_counts_holds_a_read() {
    for view in ["cat a.rs", "sed -n 1,100p a.rs", "cat -n a.rs"] {
        let session = Session::new();
        let file = session.file("a.rs", 100);
        session.bash(view);
        assert!(
            session.pre("Read", read_of(&file, 20, 40)).is_some(),
            "{view}"
        );
    }
}

#[test]
fn a_read_cut_short_holds_no_read_and_one_asked_with_a_limit_does() {
    let session = Session::new();
    let file = session.file("a.rs", 3000);
    session.read(&file, json!({"offset": 1}), (1, 2000, 3000));
    assert!(
        session.pre("Read", read_of(&file, 100, 40)).is_none(),
        "cut"
    );
    session.read(&file, json!({"offset": 1, "limit": 2000}), (1, 2000, 3000));
    assert!(
        session.pre("Read", read_of(&file, 101, 40)).is_some(),
        "the lines asked for"
    );
}

#[test]
fn a_range_of_a_few_lines_is_never_refused() {
    let session = Session::new();
    let file = session.file("a.rs", 100);
    session.read(&file, json!({}), (1, 100, 100));
    let narrow = NARROW_LINES as u64;
    assert!(session.pre("Read", read_of(&file, 40, 3)).is_none(), "3");
    assert!(
        session.pre("Read", read_of(&file, 40, narrow)).is_none(),
        "the most a narrow range takes"
    );
    assert!(
        session
            .pre("Read", read_of(&file, 40, narrow + 1))
            .is_some()
    );
    let sed = json!({"command": "sed -n 5,7p a.rs"});
    assert!(session.pre("Bash", sed).is_none(), "a command's too");
    let to_the_end = json!({"file_path": file, "offset": 95});
    assert!(
        session.pre("Read", to_the_end).is_some(),
        "a range to the end is no narrow one"
    );
}

#[test]
fn whether_a_read_opens_an_edit_is_kept_and_an_older_line_is_dropped() {
    let stamp = Stamp {
        size: 10,
        modified: 7,
    };
    for opens_edit in [true, false] {
        let record = Record {
            path: PathBuf::from("/r/a.rs"),
            first: 1,
            last: Some(9),
            stamp,
            opens_edit,
        };
        let line = record.to_line().unwrap();
        assert_eq!(Record::from_line(&line), Some(record));
    }
    assert_eq!(Record::from_line("1\t9\t10\t7\t/r/a.rs"), None, "older");
    assert_eq!(Record::from_line("1\t9\t10\t7\tyes\t/r/a.rs"), None);
}
