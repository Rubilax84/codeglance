//! Several files read whole in one call, none of them long, can cost as
//! much as one long file: past `TOGETHER_LINES` between them, they are
//! judged as one. An agent that reads them one call at a time is not
//! stopped, since each read alone is cheaper than its outline; the rule
//! is for the command that prints a folder's worth of files at once.

use super::source::SourceRead;

/// The most lines of source a call may read whole, file by file, before
/// it is refused as one long read: two long files' worth.
pub const TOGETHER_LINES: usize = 2 * super::LONG_FILE_LINES;

/// `whole`, the files read whole that git does not ignore, when their lines
/// together pass `TOGETHER_LINES`. One file alone never does: past
/// `LONG_FILE_LINES` it is judged as a long file.
pub fn read_whole_together(whole: Vec<&SourceRead>) -> Option<Vec<&SourceRead>> {
    too_many_lines(&whole).then_some(whole)
}

pub fn too_many_lines(reads: &[&SourceRead]) -> bool {
    reads.iter().map(|read| read.taken).sum::<usize>() > TOGETHER_LINES
}
