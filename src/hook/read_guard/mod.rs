//! `PreToolUse`: a long source file read whole is refused, and the refusal
//! names the outline as the way in. A range that takes most of the file is
//! a whole read too: it costs as much, and it is how an agent refused once
//! reads the file anyway. Hooks run in subagents too, where a line in the
//! prompt asking for the outline first does not reach and a deferred tool
//! goes unseen.
//!
//! Several files read whole in one call are judged together too: past
//! `TOGETHER_LINES` between them they cost what a long file does.
//!
//! "Outline first" is the rule, not "never whole": once the outline of a
//! file was shown to the context (by a refusal that carried it, or by
//! `codeglance file` or `map_file`), a whole read of that file runs while
//! it is unchanged. So does one of a file the context works on (`in_hand`:
//! it changed it, or its session claimed it on the board). Such files do
//! not count in the lines of files read together either. Nor does a file
//! that does not parse cleanly (an edit half done, conflict markers): its
//! outline stops at the error, and the read is the only way past it.
//!
//! It only ever refuses, adds context or stays silent: whatever it cannot
//! judge (another tool, a read among other commands or in a pipeline,
//! whose refusal would have the agent send the rest again, a range over a
//! part of the file, a language
//! without an outliner, a file outside git or ignored by it, a file of a
//! repository beyond the session's reach (`Reach`: a refusal comes before
//! the user is asked, and would show that repository's outline), input it
//! cannot parse) runs as asked. A refused call made again right after
//! runs, so a whole file an agent needs is one call away; the outline
//! still comes first. A context that made `IGNORED_AFTER` refused calls
//! again ignores the refusals: its whole reads run from then on, a long
//! file's with its outline added as context.

mod call;
mod edited;
mod in_hand;
mod lost_bet;
mod message;
mod outlined;
mod reads;
mod source;
mod stamp;
mod together;

pub use edited::SCAN_MAX_BYTES;
pub use in_hand::Boards;
pub(super) use outlined::{
    forget as forget_outlines, forget_at_start as forget_outlines_at_start,
    record as record_outlines,
};

pub(super) use source::repository_of;
pub use together::TOGETHER_LINES;

use super::board_memory::Memory;
use super::command_paths::CommandPaths;
use super::hatch::Hatch;
use super::verdict::Verdict;
use crate::outline::Outliners;
use crate::outlines;
use crate::render;
use crate::roots::Reach;
use in_hand::InHand;
use lost_bet::LostBets;
use message::{base_of, cap_outline, folder_of, name_of};
use outlined::Outlined;
pub(super) use reads::file_reads;
use serde_json::Value;
pub(super) use source::SourceRead;
use source::ignored_by_git;
use std::cell::OnceCell;
use std::path::{Path, PathBuf};

/// A file up to this many lines is cheaper to read than to outline first.
/// A refusal costs one more model response, which reads the whole context
/// again: about 15,000 input-token equivalents measured over 335 refusals
/// in agents' transcripts, cache reads at a tenth of the price. A file of
/// this many lines is about 4,000 tokens, written to the cache once and
/// read again by every later response; only past it does what the outline
/// leaves unread pay for that response. At 150, half the files refused
/// were under 250 lines and the refusals cost more than they saved.
pub const LONG_FILE_LINES: usize = 400;
/// A range that takes at least this share of a long file, in percent,
/// reads it whole: what it leaves unread is too little for the outline to
/// pay for itself.
pub const MOST_OF_A_FILE_PERCENT: usize = 80;
/// The most lines of a file's outline carried in a refusal, plus one line
/// saying what was left out.
pub const OUTLINE_MAX_LINES: usize = 80;
/// Where the call refused last is kept.
const REFUSED_FILE: &str = "read-refused";
/// Said at the end of a refusal that can be made again.
const WAY_PAST: &str = "If you need the whole file, make this same call again and it runs.";

pub struct ReadGuard {
    outliners: Outliners,
    /// The folder sessions keep their own files in; without an absolute
    /// one a refusal has no way past it.
    sessions: PathBuf,
    /// The boards whose claims tell the files a session works on.
    boards: Option<Boards>,
}

impl ReadGuard {
    pub fn new(outliners: Outliners) -> Self {
        ReadGuard {
            outliners,
            sessions: PathBuf::new(),
            boards: None,
        }
    }

    /// The guard that lets a refused call made again run, keeping the
    /// refusal in `sessions`.
    pub fn with_sessions(mut self, sessions: PathBuf) -> Self {
        self.sessions = sessions;
        self
    }

    /// The guard that lets a whole read of a file the session claimed on
    /// one of `boards` run.
    pub fn with_boards(mut self, boards: Boards) -> Self {
        self.boards = Some(boards);
        self
    }

    pub fn standard() -> Self {
        ReadGuard::new(Outliners::code())
    }

    /// Why the tool call of this `PreToolUse` event should not run, or
    /// `None` to let it run.
    pub fn refusal(&self, event: &Value) -> Option<String> {
        match self.verdict(event)? {
            Verdict::Refuse(reason) => Some(reason),
            Verdict::Note(_) => None,
        }
    }

    /// What to do with the tool call of this `PreToolUse` event: refuse
    /// it, let it run with a note, or `None` to let it run as it is.
    pub fn verdict(&self, event: &Value) -> Option<Verdict> {
        let reach = Reach::of_cwd(Path::new(event["cwd"].as_str()?))?;
        let asked = file_reads(event);
        let reads: Vec<SourceRead> = asked
            .iter()
            .filter_map(|read| SourceRead::of(&self.outliners, read))
            .collect();
        if !reads.iter().all(|read| read.within(&reach)) {
            return None;
        }
        let memory = self
            .sessions
            .is_absolute()
            .then(|| Memory::of(&self.sessions, event))
            .flatten();
        if let Some(memory) = &memory {
            LostBets::new(memory).ranged(ranged_files(&reads));
        }
        let whole = tracked_whole(&reads);
        let long: Vec<&SourceRead> = whole
            .iter()
            .copied()
            .filter(|read| read.lines > LONG_FILE_LINES)
            .collect();
        let outlined = memory.as_ref().map(Outlined::new);
        // Finding the folder asks git: only for a call about to be refused.
        let folder = OnceCell::new();
        let folder = || folder.get_or_init(|| folder_of(event)).as_deref();
        let new_to = |reads| self.new_to_context(reads, event, memory.as_ref(), &folder);
        let unseen = new_to(long.clone());
        if unseen.is_empty() && !long.is_empty() {
            // A refused call made again that runs for its outline shown is
            // still one made again: the hatch counts it.
            if let Some(memory) = &memory {
                Hatch::new(memory, REFUSED_FILE).take(event);
            }
            return None;
        }
        let (refused, together) = match unseen.is_empty() {
            false => (unseen, false),
            true if together::too_many_lines(&whole) => {
                (together::read_whole_together(new_to(whole))?, true)
            }
            true => return None,
        };
        let names: Vec<String> = refused.iter().map(|read| name_of(read, folder())).collect();
        let command = match base_of(refused[0], folder()) {
            Some(base) => CommandPaths::of(event).named(base, &names[0]),
            None => names[0].clone(),
        };
        let rest = asked.len() > refused.len();
        let mut reason = message::refusal(&refused, &names, &command, together, rest);
        let outline = match (together, refused.as_slice()) {
            (false, [one]) => self.outline_of(one, &command),
            _ => None,
        };
        let shown = |outline: &Option<String>| {
            if let (Some(seen), Some(_), [one]) = (&outlined, outline, refused.as_slice()) {
                seen.add(std::slice::from_ref(&one.file));
            }
        };
        if let Some(memory) = &memory {
            let hatch = Hatch::new(memory, REFUSED_FILE);
            if hatch.take(event) {
                return None;
            }
            if hatch.ignored() {
                shown(&outline);
                return outline.map(Verdict::Note);
            }
            hatch.open(event);
            LostBets::new(memory).refused(refused.iter().map(|read| read.file.as_path()));
            reason = format!("{reason} {WAY_PAST}");
        }
        shown(&outline);
        Some(Verdict::Refuse(match outline {
            Some(outline) => format!("{reason}\n\n{outline}"),
            None => reason,
        }))
    }

    /// The reads of `reads` whose outline the context of `event` was not
    /// shown, whose file it does not work on and whose outline holds the
    /// whole file. Each file left is parsed: last, as the costliest test.
    fn new_to_context<'r, 'f>(
        &self,
        reads: Vec<&'r SourceRead>,
        event: &Value,
        memory: Option<&Memory>,
        folder: &impl Fn() -> Option<&'f Path>,
    ) -> Vec<&'r SourceRead> {
        self.unseen_or_unheld(reads, event, memory, folder)
            .into_iter()
            .filter(|read| !read.has_parse_errors(&self.outliners))
            .collect()
    }

    /// The reads of `reads` whose outline the context of `event` was not
    /// shown, whose bet was not lost and whose file it does not work on;
    /// all of them without a `memory` of the context. `folder` asks git, only when one is left.
    fn unseen_or_unheld<'r, 'f>(
        &self,
        reads: Vec<&'r SourceRead>,
        event: &Value,
        memory: Option<&Memory>,
        folder: &impl Fn() -> Option<&'f Path>,
    ) -> Vec<&'r SourceRead> {
        let Some(memory) = memory else {
            return reads;
        };
        let (outlined, bets) = (Outlined::new(memory), LostBets::new(memory));
        let unseen: Vec<&SourceRead> = reads
            .into_iter()
            .filter(|read| !outlined.has(&read.file) && !bets.lost(&read.file))
            .collect();
        if unseen.is_empty() {
            return unseen;
        }
        InHand {
            memory,
            event,
            boards: self.boards.as_ref(),
            folder: folder(),
        }
        .others(unseen)
    }

    /// The file's outline as `codeglance file <command>` prints it, capped
    /// to `OUTLINE_MAX_LINES` lines; `None` when the file has no symbols to show.
    fn outline_of(&self, read: &SourceRead, command: &str) -> Option<String> {
        let bytes = read.bytes()?;
        let outline = outlines::parse(&self.outliners, &read.relative, &bytes);
        if outline.symbols.is_empty() {
            return None;
        }
        Some(cap_outline(&render::file_outline(&outline), command))
    }
}

/// The reads of `reads` that take most of their file, those git ignores
/// left out. Git is asked once, each file once however often it is read,
/// and only when one of the reads is long or they are long together: what
/// no rule would refuse needs no answer. A file read twice still counts
/// twice in the lines together: the call prints it twice.
fn tracked_whole(reads: &[SourceRead]) -> Vec<&SourceRead> {
    let whole: Vec<&SourceRead> = reads.iter().filter(|read| read.takes_most()).collect();
    let judged =
        whole.iter().any(|read| read.lines > LONG_FILE_LINES) || together::too_many_lines(&whole);
    if !judged {
        return whole;
    }
    let ignored = ignored_by_git(whole.iter().map(|read| read.file.as_path()));
    whole
        .into_iter()
        .filter(|read| !ignored.contains(&read.file))
        .collect()
}

/// The files of `reads` read by a range over part of them: what an agent
/// refused a whole file comes back with.
fn ranged_files(reads: &[SourceRead]) -> impl Iterator<Item = &Path> {
    reads
        .iter()
        .filter(|read| read.range.is_some() && !read.takes_most())
        .map(|read| read.file.as_path())
}

/// The hook's answer on stdout that refuses the tool call with `reason`.
pub fn refusal_output(reason: &str) -> Value {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod outlined_tests;

#[cfg(test)]
mod in_hand_tests;
