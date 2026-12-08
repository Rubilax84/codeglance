//! Where the `cd`s of a line move the commands after them.

use super::{Scope, Segment, is_plain, words};
use std::path::{Path, PathBuf};

/// The program that changes the directory.
pub const CD: &str = "cd";
/// `cd -`, back to a directory the line does not show.
const PREVIOUS_DIR: &str = "-";
const HOME_DIR: &str = "~";

/// Whether the simple command is a `cd`.
pub fn is_cd(segment: &Segment) -> bool {
    words(&segment.text).first().map(String::as_str) == Some(CD)
}

/// Every command of a line but its `cd`s, by its place in `segments`, with
/// the directory the `cd`s before it moved to: relative to where the line
/// starts, absolute after a `cd` to an absolute path or to `home` (`~`).
/// A command whose output is captured (`$( ... )`) is left out, shown to
/// no one. It stops at a `cd` it cannot follow: `cd -`, an expansion, a
/// `cd` in a pipe or in parentheses (a subshell, which moves nothing after
/// it), `~` without a home.
pub fn located(segments: &[Segment], home: Option<&Path>) -> Vec<(usize, PathBuf)> {
    let mut dir = PathBuf::new();
    let mut located = Vec::new();
    for (at, segment) in segments.iter().enumerate() {
        if segment.scope == Scope::Captured {
            continue;
        }
        if !is_cd(segment) {
            located.push((at, dir.clone()));
            continue;
        }
        let in_pipe = segment.piped || segments.get(at + 1).is_some_and(|next| next.piped);
        match cd_target(&segment.text, home) {
            Some(to) if !in_pipe && segment.scope == Scope::Line => dir.push(to),
            _ => break,
        }
    }
    located
}

/// Where a `cd` with one plain argument goes; `~` and `~/...` from `home`.
fn cd_target(text: &str, home: Option<&Path>) -> Option<PathBuf> {
    let argument = text.trim().strip_prefix(CD)?.trim_start();
    if let Some(rest) = argument.strip_prefix(HOME_DIR) {
        let under = rest.strip_prefix('/').or(rest.is_empty().then_some(""))?;
        let words = words(under);
        return match words.as_slice() {
            [] => home.map(Path::to_path_buf),
            [one] if is_plain(under) => home.map(|home| home.join(one)),
            _ => None,
        };
    }
    match words(text).as_slice() {
        [_, to] if is_plain(text) && to != PREVIOUS_DIR => Some(PathBuf::from(to)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::segments;

    #[test]
    fn a_cd_is_a_command_whose_first_word_is_cd() {
        let cds: Vec<bool> = segments("cd a && 'cd' b; cdk c; echo cd")
            .iter()
            .map(is_cd)
            .collect();
        assert_eq!(cds, [true, true, false, false], "quotes come off a cd too");
    }

    #[test]
    fn the_commands_after_a_cd_are_located_in_its_folder() {
        let line = segments("cd a && cat x; cd ~/b && cat y");
        let home = Path::new("/home/me");
        assert_eq!(
            located(&line, Some(home)),
            [(1, PathBuf::from("a")), (3, PathBuf::from("/home/me/b"))]
        );
    }
}
