//! How large a diff is, asked of git (`--shortstat`) or of GitHub
//! (`gh pr view --json`), and what it holds when it is over the limit.
//! Anything that fails or takes too long is no answer: the guard stays
//! silent.

use super::command::{Diff, GitDiff, PrDiff, Subcommand};
use crate::process;
use crate::repo::neutral_git::{self, DIFF_OPTIONS};
use serde_json::Value;
use std::ffi::OsString;
use std::process::Command;
use std::time::Duration;

/// How long `gh pr view` may take: past it the call runs as asked.
const GH_TIMEOUT: Duration = Duration::from_secs(3);
const GIT_TIMEOUT: Duration = Duration::from_secs(4);
/// Room for long names in `--stat`, so a name is not cut short.
const STAT_WIDTH: &str = "--stat=200,160";
/// Paths from the top level whatever `diff.relative` says, so each can be
/// named from the event's cwd.
const FROM_TOP_LEVEL: &str = "--no-relative";
/// No commit header before the stat of a `git show`.
const NO_HEADER: &str = "--format=";

/// The files a large diff changes, and how much.
#[derive(Debug, PartialEq, Eq)]
pub struct Overview {
    pub changed: usize,
    /// One line for each file, the largest first for a pull request, as
    /// git lists them for a revision.
    pub files: Vec<FileLine>,
    /// The total, in words.
    pub summary: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct FileLine {
    /// From the repository's top level, as git and GitHub list it.
    pub path: String,
    /// How much it changes, as the line after its path says it.
    pub counts: String,
}

/// Where the programs are, and how long GitHub is waited for.
pub struct Measurer {
    git: OsString,
    gh: OsString,
    gh_timeout: Duration,
}

impl Measurer {
    pub fn standard() -> Self {
        Measurer::with_gh("gh".into(), GH_TIMEOUT)
    }

    pub fn with_gh(gh: OsString, gh_timeout: Duration) -> Self {
        Measurer {
            git: "git".into(),
            gh,
            gh_timeout,
        }
    }

    /// What `diff` changes when it is more than `limit` lines; `None` for a
    /// smaller one, and for one that could not be measured.
    pub fn larger_than(&self, diff: &Diff, limit: usize) -> Option<Overview> {
        match diff {
            Diff::Git(git) => self.git_overview(git, limit),
            Diff::Pr(pr) => self.pr_overview(pr, limit),
        }
    }

    fn git_overview(&self, diff: &GitDiff, limit: usize) -> Option<Overview> {
        let changed = changed_lines(&self.git(diff, &["--shortstat"])?)?;
        if changed <= limit {
            return None;
        }
        let stat = self.git(diff, &[STAT_WIDTH, FROM_TOP_LEVEL])?;
        let mut lines: Vec<&str> = stat
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let summary = lines.pop()?.trim().to_owned();
        let files = lines
            .into_iter()
            .filter_map(|line| {
                let (path, counts) = line.split_once('|')?;
                let path = path.trim().to_owned();
                // The count, without the bar of `+` and `-` after it.
                let counts: Vec<&str> = counts
                    .split_whitespace()
                    .take_while(|word| !word.chars().all(|c| c == '+' || c == '-'))
                    .collect();
                let counts = counts.join(" ");
                Some(FileLine { path, counts })
            })
            .collect();
        Some(Overview {
            changed,
            files,
            summary,
        })
    }

    /// The call's own revisions with `output` asked of it instead of a patch.
    fn git(&self, diff: &GitDiff, output: &[&str]) -> Option<String> {
        process::output(self.git_command(diff, output)?, GIT_TIMEOUT)
    }

    /// The neutral options come after the call's own, so where the two name
    /// the same option, git takes ours, the last. The call names no path
    /// (`command` leaves such a call alone), so nothing it gave would turn
    /// an option after it into a path.
    fn git_command(&self, diff: &GitDiff, output: &[&str]) -> Option<Command> {
        let mut git = neutral_git::command(&self.git, &diff.dir).ok()?;
        git.arg(diff.subcommand.name())
            .args(output)
            .args(diff.measured_args())
            .args(DIFF_OPTIONS);
        if diff.subcommand == Subcommand::Show {
            git.arg(NO_HEADER);
        }
        Some(git)
    }

    fn pr_overview(&self, diff: &PrDiff, limit: usize) -> Option<Overview> {
        let mut gh = Command::new(&self.gh);
        gh.current_dir(&diff.dir)
            .args([
                "pr",
                "view",
                &diff.number,
                "--json",
                "additions,deletions,files",
            ])
            .args(&diff.repo);
        let answer = process::output(gh, self.gh_timeout)?;
        pr_overview(&serde_json::from_str(&answer).ok()?, limit)
    }
}

/// The overview of the answer of `gh pr view`, when over `limit`.
fn pr_overview(answer: &Value, limit: usize) -> Option<Overview> {
    let additions = answer["additions"].as_u64()? as usize;
    let deletions = answer["deletions"].as_u64()? as usize;
    let changed = additions + deletions;
    if changed <= limit {
        return None;
    }
    let mut files: Vec<(usize, FileLine)> = answer["files"]
        .as_array()?
        .iter()
        .filter_map(|file| {
            let path = file["path"].as_str()?;
            let (added, removed) = (file["additions"].as_u64()?, file["deletions"].as_u64()?);
            let file = FileLine {
                path: path.to_owned(),
                counts: format!("{} +{added} -{removed}", added + removed),
            };
            Some(((added + removed) as usize, file))
        })
        .collect();
    files.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    let summary = format!(
        "{} files changed, {additions} insertions(+), {deletions} deletions(-)",
        files.len()
    );
    Some(Overview {
        changed,
        files: files.into_iter().map(|(_, file)| file).collect(),
        summary,
    })
}

/// Insertions and deletions of a `--shortstat` line; none printed is none
/// changed.
fn changed_lines(shortstat: &str) -> Option<usize> {
    let changes = shortstat
        .split(',')
        .filter(|part| part.contains("insertion") || part.contains("deletion"));
    changes
        .map(|part| part.split_whitespace().next()?.parse::<usize>().ok())
        .sum::<Option<usize>>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The call's own options would override the neutral ones if they came
    /// after them: git takes the last of an option given twice.
    #[test]
    fn the_neutral_options_come_after_the_call_s_own() {
        let dir = tempfile::tempdir().unwrap();
        let init = Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(init.success());
        let measurer = Measurer::standard();
        for subcommand in [Subcommand::Diff, Subcommand::Show] {
            let diff = GitDiff {
                dir: dir.path().to_path_buf(),
                subcommand,
                args: vec!["-w".into(), "HEAD".into()],
            };
            let git = measurer.git_command(&diff, &["--shortstat"]).unwrap();
            let args: Vec<&str> = git.get_args().filter_map(|arg| arg.to_str()).collect();
            let call = args.iter().position(|arg| *arg == "HEAD").unwrap();
            let neutral = args
                .windows(DIFF_OPTIONS.len())
                .position(|window| window == DIFF_OPTIONS)
                .unwrap();
            assert!(neutral > call, "{args:?}");
            assert_eq!(git.get_current_dir(), None, "-C names the folder");
            assert!(args.contains(&Path::new(dir.path()).to_str().unwrap()));
        }
    }
}
