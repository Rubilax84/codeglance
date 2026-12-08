//! Whether a read was made already: the newest kept read of the same
//! file, unchanged since, that took every line asked for.

use super::record::Record;

/// A range of at most this many lines is never refused: an agent asking
/// for so few aims at the lines it is about to edit or check, and a
/// refusal with the call made again costs about what they do.
pub const NARROW_LINES: usize = 20;

/// The read that holds `asked`; none for a narrow range. A Read tool call
/// (`by_read_tool`) is held only by a read Claude Code counts for an Edit:
/// after any other the agent needs it to edit the file.
pub fn covering<'a>(kept: &'a [Record], asked: &Record, by_read_tool: bool) -> Option<&'a Record> {
    if is_narrow(asked) {
        return None;
    }
    kept.iter()
        .rev()
        .find(|record| record.covers(asked) && (record.opens_edit || !by_read_tool))
}

/// Whether `asked` is a range of at most `NARROW_LINES` lines.
fn is_narrow(asked: &Record) -> bool {
    asked
        .last
        .is_some_and(|last| (last + 1).saturating_sub(asked.first) <= NARROW_LINES)
}
