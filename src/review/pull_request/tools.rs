//! `gh` and `glab`, run argv only, in the repository, with an end to the
//! wait. Their stderr is never read: it may name an account.

use super::{PullRequest, PullRequests};
use crate::hook::diff_guard::process::{self, Failure};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a forge's tool may take: it talks to the network.
const TOOL_TIMEOUT: Duration = Duration::from_secs(20);

/// One command line tool and what to tell when it does not answer.
struct Tool {
    program: OsString,
    name: &'static str,
    /// What the person does when it is missing or not signed in.
    fix: &'static str,
    dir: PathBuf,
    timeout: Duration,
}

impl Tool {
    /// The JSON the tool prints for `args`, or a one-line reason it did not.
    fn json(&self, args: &[String]) -> Result<Value> {
        let name = self.name;
        let fix = self.fix;
        let answer =
            process::run(&self.program, args, &self.dir, self.timeout).map_err(|failure| {
                match failure {
                    Failure::NotStarted => anyhow!("`{name}` could not be run: {fix}"),
                    Failure::Failed => anyhow!("`{name}` failed: check the number, then {fix}"),
                    Failure::TimedOut => anyhow!(
                        "`{name}` took over {} s and was stopped: check the network, then {fix}",
                        self.timeout.as_secs()
                    ),
                }
            })?;
        serde_json::from_str(&answer)
            .map_err(|_| anyhow!("`{name}` did not print JSON: update it, then {fix}"))
    }
}

/// A non-empty string field.
fn text(answer: &Value, key: &str) -> Option<String> {
    answer[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn request(tool: &Tool, answer: &Value, base: &str, head: &str) -> Result<PullRequest> {
    match (text(answer, base), text(answer, head)) {
        (Some(base), Some(head)) => Ok(PullRequest { base, head }),
        _ => bail!(
            "`{}` printed no `{base}` or `{head}`: update it, then {}",
            tool.name,
            tool.fix
        ),
    }
}

/// A GitHub pull request, through `gh pr view`.
pub struct GitHubCli(Tool);

impl GitHubCli {
    pub fn new(dir: &Path) -> GitHubCli {
        GitHubCli::with_program("gh".into(), dir, TOOL_TIMEOUT)
    }

    pub fn with_program(program: OsString, dir: &Path, timeout: Duration) -> GitHubCli {
        GitHubCli(Tool {
            program,
            name: "gh",
            fix: "install gh and run gh auth login",
            dir: dir.to_path_buf(),
            timeout,
        })
    }
}

impl PullRequests for GitHubCli {
    fn find(&self, number: u32) -> Result<PullRequest> {
        let args = [
            "pr",
            "view",
            &number.to_string(),
            "--json",
            "baseRefName,headRefOid",
        ]
        .map(String::from);
        let answer = self.0.json(&args)?;
        request(&self.0, &answer, "baseRefName", "headRefOid")
    }
}

/// A GitLab merge request, through `glab mr view`.
pub struct GitLabCli(Tool);

impl GitLabCli {
    pub fn new(dir: &Path) -> GitLabCli {
        GitLabCli::with_program("glab".into(), dir, TOOL_TIMEOUT)
    }

    pub fn with_program(program: OsString, dir: &Path, timeout: Duration) -> GitLabCli {
        GitLabCli(Tool {
            program,
            name: "glab",
            fix: "install glab and run glab auth login",
            dir: dir.to_path_buf(),
            timeout,
        })
    }
}

impl PullRequests for GitLabCli {
    fn find(&self, number: u32) -> Result<PullRequest> {
        let args = ["mr", "view", &number.to_string(), "--output", "json"].map(String::from);
        let answer = self.0.json(&args)?;
        request(&self.0, &answer, "target_branch", "sha")
    }
}
