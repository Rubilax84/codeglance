//! What a `PostToolUse` event of a read shows the agent: each file of the
//! repository it read, whole as it came back. An output cut short or
//! failed is kept of nothing, so a read of what it left out is never
//! refused.

use super::record::Record;
use crate::hook::BASH_TOOL;
use crate::hook::read_guard::{READ_TOOL, only_file_reads, repository_of};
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
            .into_iter()
            .collect(),
        Some(BASH_TOOL) if bash_whole(response) => reads.iter().filter_map(Record::of).collect(),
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
    let last = (first + count).checked_sub(1).filter(|_| count > 0)?;
    Some(Record {
        first,
        last: (last < total).then_some(last),
        ..record
    })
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
