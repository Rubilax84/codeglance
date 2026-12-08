//! Several files read whole in one call, none of them long, can cost as
//! much as long files: past `TOGETHER_LINES` between them, they are
//! judged as one. Each short file alone is cheaper to read than to
//! outline, and so are a few of them named in one call: an agent reading
//! the neighbours it is about to change needs them all, and a refusal only
//! costs it a retry. The rule is for the command that prints a folder's
//! worth of files at once, where one outline of the folder pays.
//! Files whose outline the context saw or that it works on do not count.

use super::source::SourceRead;

/// The most lines of source a call may read whole, file by file, before
/// it is refused as one long read: four long files' worth, so no call of
/// up to four short files is ever refused.
pub const TOGETHER_LINES: usize = 4 * super::LONG_FILE_LINES;

/// `whole`, the files read whole that count, when their lines together
/// pass `TOGETHER_LINES`. One file alone never does: past
/// `LONG_FILE_LINES` it is judged as a long file.
pub fn read_whole_together(whole: Vec<&SourceRead>) -> Option<Vec<&SourceRead>> {
    too_many_lines(&whole).then_some(whole)
}

pub fn too_many_lines(reads: &[&SourceRead]) -> bool {
    reads.iter().map(|read| read.taken).sum::<usize>() > TOGETHER_LINES
}
