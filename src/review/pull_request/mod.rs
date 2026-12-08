//! `review --pr <N>`: the commit the checked out pull or merge request
//! left its target branch at, to review the change from. The forge is told
//! apart by the `origin` remote; its own command line tool (`gh`, `glab`)
//! says which branch the request targets and which commit is its head.
//! Nothing is fetched, checked out or written.

mod host;
mod tools;

pub use host::{Host, host_of};
pub use tools::{GitHubCli, GitLabCli};

use crate::diff;
use crate::repo::git;
use anyhow::{Result, bail, ensure};
use std::path::Path;

/// What a review of a request needs of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    /// The branch it targets, as the forge names it (`main`).
    pub base: String,
    /// The commit its branch ends at.
    pub head: String,
}

/// A forge's pull or merge requests.
pub trait PullRequests {
    fn find(&self, number: u32) -> Result<PullRequest>;
}

/// The merge base of `HEAD` and the target of request `number` in the
/// repository at `root`, asked of the forge through `requests`.
pub fn merge_base(root: &Path, number: u32, requests: &dyn PullRequests) -> Result<String> {
    let request = requests.find(number)?;
    ensure!(
        is_branch_name(&request.base),
        "PR {number} targets `{}`, which is not a branch name to build a ref from: use --diff",
        request.base
    );
    let head = diff::resolve(root, "HEAD")?;
    ensure!(
        head.eq_ignore_ascii_case(&request.head),
        "PR {number}'s head is {}, HEAD is {}: check it out first (gh pr checkout {number} / glab mr checkout {number})",
        short(&request.head),
        short(&head)
    );
    let base = &request.base;
    let Ok(target) = diff::resolve(root, &format!("origin/{base}")) else {
        bail!("origin/{base} is not here: run git fetch origin {base}");
    };
    // git exits 1, printing nothing, when the two share no commit.
    let common = git::run(root, &["merge-base", &head, &target])
        .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
        .unwrap_or_default();
    ensure!(
        !common.is_empty(),
        "HEAD and origin/{base} share no commit: use --diff"
    );
    Ok(common)
}

/// The merge base for request `number`, the forge found from `origin`.
pub fn checked_out(root: &Path, number: u32) -> Result<String> {
    let url = git::run(root, &["remote", "get-url", "origin"])
        .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
        .map_err(|_| anyhow::anyhow!("this repository has no `origin` remote: use --diff <ref>"))?;
    match host_of(&url) {
        Some(Host::GitHub) => merge_base(root, number, &GitHubCli::new(root)),
        Some(Host::GitLab) => merge_base(root, number, &GitLabCli::new(root)),
        None => bail!(
            "`origin` is not on github.com or gitlab.com, the hosts --pr knows: use --diff <ref>"
        ),
    }
}

/// A name that is one word and cannot be read as an option.
fn is_branch_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn short(commit: &str) -> String {
    commit.chars().take(7).collect()
}
