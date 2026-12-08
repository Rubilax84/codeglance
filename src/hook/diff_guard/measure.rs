//! How large a diff is, asked of git (`--shortstat`) or of GitHub
//! (`gh pr view --json`), and what it holds when it is over the limit.
//! Anything that fails or takes too long is no answer: the guard stays
//! silent.

use super::command::{Diff, GitDiff, PrDiff, Subcommand};
use super::process;
use serde_json::Value;
use std::ffi::OsString;
use std::time::Duration;

/// How long `gh pr view` may take: past it the call runs as asked.
const GH_TIMEOUT: Duration = Duration::from_secs(3);
const GIT_TIMEOUT: Duration = Duration::from_secs(4);
/// Added to every measuring call: no external program, however configured.
const MEASURING: &[&str] = &["--no-ext-diff", "--no-textconv"];
/// Room for long names in `--stat`, so a name is not cut short.
const STAT_WIDTH: &str = "--stat=200,160";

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
    pub path: String,
    pub line: String,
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
        let changed = changed_lines(&self.git(diff, "--shortstat")?)?;
        if changed <= limit {
            return None;
        }
        let stat = self.git(diff, STAT_WIDTH)?;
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
                let line = format!("{path} | {}", counts.join(" "));
                Some(FileLine { path, line })
            })
            .collect();
        Some(Overview {
            changed,
            files,
            summary,
        })
    }

    /// The call's own revisions with `output` asked of it instead of a patch.
    fn git(&self, diff: &GitDiff, output: &str) -> Option<String> {
        // Ours first: git refuses an option after a path.
        let mut args = vec![diff.subcommand.name().to_owned(), output.to_owned()];
        args.extend(MEASURING.iter().map(|option| (*option).to_owned()));
        if diff.subcommand == Subcommand::Show {
            args.push("--format=".to_owned());
        }
        args.extend(diff.args.iter().cloned());
        process::output(&self.git, &args, &diff.dir, GIT_TIMEOUT)
    }

    fn pr_overview(&self, diff: &PrDiff, limit: usize) -> Option<Overview> {
        let mut args: Vec<String> = [
            "pr",
            "view",
            &diff.number,
            "--json",
            "additions,deletions,files",
        ]
        .map(String::from)
        .into();
        args.extend(diff.repo.iter().cloned());
        let answer = process::output(&self.gh, &args, &diff.dir, self.gh_timeout)?;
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
            let line = format!("{path} | {} +{added} -{removed}", added + removed);
            let file = FileLine {
                path: path.to_owned(),
                line,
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
