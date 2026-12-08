//! What a `PostToolUse` event of a read shows the agent: each file of the
//! repository it read, whole as it came back. An output cut short or
//! failed is kept of nothing, so a read of what it left out is never
//! refused.

use super::record::Record;
use crate::hook::BASH_TOOL;
use crate::hook::read_guard::{READ_TOOL, only_file_reads, repository_of};
use crate::shell;
use serde_json::Value;

/// Set on a Bash answer too long to show: the agent saw a part of it.
const PERSISTED: &str = "persistedOutputPath";

/// The reads `event` showed whole, of files in a repository.
pub fn shown(event: &Value) -> Vec<Record> {
    let Some(reads) = only_file_reads(event) else {
        return Vec::new();
    };
    let response = &event["tool_response"];
    let records: Vec<Record> = match event["tool_name"].as_str() {
        Some(READ_TOOL) => reads
            .first()
            .and_then(Record::of)
            .and_then(|record| read_tool_lines(response, record))
            .map(|record| Record {
                opens_edit: !cut_short(&event["tool_input"], &record),
                ..record
            })
            .into_iter()
            .collect(),
        Some(BASH_TOOL) if bash_whole(response) => {
            let opens_edit = reads.len() == 1
                && event["tool_input"]["command"]
                    .as_str()
                    .is_some_and(views_one_file);
            reads
                .iter()
                .filter_map(Record::of)
                .map(|record| Record {
                    opens_edit,
                    ..record
                })
                .collect()
        }
        _ => Vec::new(),
    };
    records
        .into_iter()
        .filter(|record| repository_of(&record.path).is_some())
        .collect()
}

/// `record` with the lines the Read tool returned, which stops short of a
/// long file's end without a limit; `None` for an answer with no lines
/// (an image, a notebook, a file unchanged since the last Read).
fn read_tool_lines(response: &Value, record: Record) -> Option<Record> {
    let file = &response["file"];
    let first = file["startLine"].as_u64()? as usize;
    let count = file["numLines"].as_u64()? as usize;
    let total = file["totalLines"].as_u64()? as usize;
    let last = first
        .saturating_add(count)
        .checked_sub(1)
        .filter(|_| count > 0)?;
    Some(Record {
        first,
        last: (last < total).then_some(last),
        ..record
    })
}

/// Whether a Read asked with no `limit` stopped short of the file's end:
/// Claude Code's `PARTIAL view`, which it does not count for an Edit.
fn cut_short(input: &Value, record: &Record) -> bool {
    input["limit"].is_null() && record.last.is_some()
}

/// Whether a command reading one file is one Claude Code counts as the
/// read an Edit needs: one simple command, no pipe, no redirection, no
/// expansion (<https://code.claude.com/docs/en/tools-reference>, Edit).
fn views_one_file(command: &str) -> bool {
    shell::segments(command).len() == 1 && shell::is_plain(command)
}

/// Whether a Bash answer came back whole: not interrupted, nothing on
/// stderr (a file it could not read), not too long to show.
pub fn bash_whole(response: &Value) -> bool {
    response["stdout"].is_string()
        && response["interrupted"] != true
        && response["isImage"] != true
        && response[PERSISTED].is_null()
        && response["stderr"].as_str().unwrap_or_default().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record() -> Record {
        let file = tempfile::NamedTempFile::new().unwrap();
        let read = crate::hook::read_guard::FileRead {
            path: file.path().to_path_buf(),
            first: usize::MAX - 1,
            count: Some(usize::MAX),
        };
        let record = Record::of(&read).unwrap();
        assert_eq!(
            record.last,
            Some(usize::MAX - 1),
            "a huge range stops at the last line"
        );
        record
    }

    #[test]
    fn lines_past_what_a_line_number_holds_stop_at_the_last_one() {
        let huge = u64::MAX;
        let answer = json!({"file": {"startLine": huge, "numLines": huge, "totalLines": huge}});
        let kept = read_tool_lines(&answer, record()).unwrap();
        assert_eq!((kept.first, kept.last), (usize::MAX, Some(usize::MAX - 1)));
        let none = json!({"file": {"startLine": huge, "numLines": 0, "totalLines": huge}});
        assert!(read_tool_lines(&none, record()).is_none(), "no lines");
        let some = json!({"file": {"startLine": 3, "numLines": 2, "totalLines": 9}});
        let kept = read_tool_lines(&some, record()).unwrap();
        assert_eq!((kept.first, kept.last), (3, Some(4)));
    }
}
