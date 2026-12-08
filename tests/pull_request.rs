#![cfg(unix)]

mod support;

use anyhow::{Result, anyhow};
use codeglance::review::pull_request::{
    GitHubCli, GitLabCli, Host, PullRequest, PullRequests, checked_out, host_of, merge_base,
};
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;
use support::TempRepo;

/// A forge that answers with a request fixed by the test.
struct Fake(PullRequest);

impl PullRequests for Fake {
    fn find(&self, _number: u32) -> Result<PullRequest> {
        Ok(self.0.clone())
    }
}

/// A forge that knows no such request.
struct Unknown;

impl PullRequests for Unknown {
    fn find(&self, number: u32) -> Result<PullRequest> {
        Err(anyhow!("no request {number}"))
    }
}

fn request(base: &str, head: &str) -> Fake {
    Fake(PullRequest {
        base: base.into(),
        head: head.into(),
    })
}

/// `main` with a function, as `origin/main` knows it, and `feature` one
/// commit on, checked out. Returns the repository and the two commits.
fn feature_branch() -> (TempRepo, String, String) {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function one() {}\n").commit();
    let base = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(&["update-ref", "refs/remotes/origin/main", &base]);
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write(
        "a.ts",
        "export function one() {}\nexport function two() {}\n",
    )
    .commit();
    let head = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    (repo, base, head)
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn error(result: Result<impl std::fmt::Debug>) -> String {
    format!("{}", result.unwrap_err())
}

// --- the host, from the origin URL

#[test]
fn github_urls_in_every_form_are_github() {
    for url in [
        "git@github.com:owner/repo.git",
        "git@github.com:owner/repo",
        "https://github.com/owner/repo.git",
        "https://github.com/owner/repo",
        "https://user@github.com/owner/repo",
        "ssh://git@github.com/owner/repo.git",
        "ssh://git@github.com:22/owner/repo.git",
        "https://GitHub.com/owner/repo",
    ] {
        assert_eq!(host_of(url), Some(Host::GitHub), "{url}");
    }
}

#[test]
fn gitlab_urls_in_every_form_are_gitlab() {
    for url in [
        "git@gitlab.com:group/sub/repo.git",
        "https://gitlab.com/group/repo",
        "ssh://git@gitlab.com/group/repo.git",
        "https://gitlab.example.org/group/repo.git",
        "git@my-gitlab.example.org:group/repo.git",
    ] {
        assert_eq!(host_of(url), Some(Host::GitLab), "{url}");
    }
}

#[test]
fn other_hosts_are_neither() {
    for url in [
        "https://example.com/owner/repo.git",
        "git@bitbucket.org:owner/repo.git",
        "https://example.com/gitlab/github.com",
        "https://github.com.example.org/owner/repo",
        "https://notgithub.com/owner/repo",
        "git@example.com:github.com/repo.git",
        "",
    ] {
        assert_eq!(host_of(url), None, "{url}");
    }
}

// --- the tools: argv, JSON, and each way they fail

#[test]
fn gh_is_asked_for_the_target_and_the_head_and_its_json_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let args = dir.path().join("args");
    let gh = script(
        dir.path(),
        "gh",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\necho '{{\"baseRefName\":\"main\",\"headRefOid\":\"abc123\",\"title\":\"x\"}}'",
            args.display()
        ),
    );
    let found = GitHubCli::with_program(gh.into(), dir.path(), Duration::from_secs(5))
        .find(7)
        .unwrap();
    assert_eq!(found.base, "main");
    assert_eq!(found.head, "abc123");
    assert_eq!(
        fs::read_to_string(args).unwrap(),
        "pr\nview\n7\n--json\nbaseRefName,headRefOid\n"
    );
}

#[test]
fn glab_is_asked_for_the_mr_and_its_json_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let args = dir.path().join("args");
    let glab = script(
        dir.path(),
        "glab",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\necho '{{\"target_branch\":\"dev\",\"sha\":\"def456\",\"iid\":3}}'",
            args.display()
        ),
    );
    let found = GitLabCli::with_program(glab.into(), dir.path(), Duration::from_secs(5))
        .find(3)
        .unwrap();
    assert_eq!(found.base, "dev");
    assert_eq!(found.head, "def456");
    assert_eq!(
        fs::read_to_string(args).unwrap(),
        "mr\nview\n3\n--output\njson\n"
    );
}

#[test]
fn bad_json_or_missing_fields_are_one_line_naming_the_tool() {
    let dir = tempfile::tempdir().unwrap();
    for (body, wanted) in [
        ("echo 'not json'", "did not print JSON"),
        ("echo '{}'", "printed no"),
        (
            "echo '{\"baseRefName\":\"\",\"headRefOid\":\"x\"}'",
            "printed no",
        ),
        (
            "echo '{\"baseRefName\":3,\"headRefOid\":\"x\"}'",
            "printed no",
        ),
    ] {
        let gh = script(dir.path(), "gh", body);
        let tool = GitHubCli::with_program(gh.into(), dir.path(), Duration::from_secs(5));
        let message = error(tool.find(1));
        assert!(message.contains(wanted), "{message}");
        assert!(message.contains("`gh`") && message.contains("gh auth login"));
        assert!(!message.contains('\n'));
    }
    let glab = script(dir.path(), "glab", "echo '{\"sha\":\"x\"}'");
    let message =
        error(GitLabCli::with_program(glab.into(), dir.path(), Duration::from_secs(5)).find(1));
    assert!(message.contains("`glab` printed no"), "{message}");
}

#[test]
fn a_missing_tool_says_how_to_install_it() {
    let dir = tempfile::tempdir().unwrap();
    let nowhere: OsString = dir.path().join("nothing-here").into();
    let message =
        error(GitHubCli::with_program(nowhere.clone(), dir.path(), Duration::from_secs(5)).find(1));
    assert!(
        message.contains("`gh` could not be run: install gh and run gh auth login"),
        "{message}"
    );
    let message =
        error(GitLabCli::with_program(nowhere, dir.path(), Duration::from_secs(5)).find(1));
    assert!(
        message.contains("install glab and run glab auth login"),
        "{message}"
    );
}

#[test]
fn a_failing_tool_is_one_line_and_its_stderr_is_not_printed() {
    let dir = tempfile::tempdir().unwrap();
    let gh = script(dir.path(), "gh", "echo 'secret-account-name' >&2\nexit 1");
    let message =
        error(GitHubCli::with_program(gh.into(), dir.path(), Duration::from_secs(5)).find(1));
    assert!(message.contains("`gh` failed"), "{message}");
    assert!(!message.contains("secret-account-name") && !message.contains('\n'));
}

#[test]
fn a_tool_that_hangs_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let gh = script(dir.path(), "gh", "sleep 30");
    let started = std::time::Instant::now();
    let message =
        error(GitHubCli::with_program(gh.into(), dir.path(), Duration::from_millis(200)).find(1));
    assert!(message.contains("was stopped"), "{message}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

// --- the merge base

#[test]
fn the_merge_base_is_where_the_branch_left_its_target() {
    let (repo, base, head) = feature_branch();
    // The target moves on; the branch still left it at `base`.
    repo.git(&["checkout", "-q", "-b", "elsewhere", "main"]);
    repo.write("b.ts", "export const b = 1;\n").commit();
    let moved = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(&["update-ref", "refs/remotes/origin/main", &moved]);
    repo.git(&["checkout", "-q", "feature"]);
    let found = merge_base(repo.root(), 7, &request("main", &head)).unwrap();
    assert_eq!(found, base);
}

#[test]
fn a_head_that_is_not_checked_out_is_refused_with_both_short_shas() {
    let (repo, _, head) = feature_branch();
    let other = "f".repeat(40);
    let message = error(merge_base(repo.root(), 7, &request("main", &other)));
    assert_eq!(
        message,
        format!(
            "PR 7's head is fffffff, HEAD is {}: check it out first (gh pr checkout 7 / glab mr checkout 7)",
            &head[..7]
        )
    );
}

#[test]
fn a_target_not_fetched_says_to_fetch_it() {
    let (repo, _, head) = feature_branch();
    let message = error(merge_base(repo.root(), 7, &request("release", &head)));
    assert_eq!(
        message,
        "origin/release is not here: run git fetch origin release"
    );
}

#[test]
fn a_local_branch_of_the_name_is_not_the_fetched_target() {
    let (repo, _, head) = feature_branch();
    repo.git(&["branch", "release", "main"]);
    let message = error(merge_base(repo.root(), 7, &request("release", &head)));
    assert_eq!(
        message,
        "origin/release is not here: run git fetch origin release"
    );
}

#[test]
fn a_target_name_that_could_be_an_option_or_two_words_is_refused() {
    let (repo, _, head) = feature_branch();
    for base in [
        "-main",
        "--upload-pack=x",
        "ma in",
        "main\n",
        "",
        "tab\tbed",
    ] {
        let message = error(merge_base(repo.root(), 7, &request(base, &head)));
        assert!(message.contains("not a branch name"), "{base:?}: {message}");
    }
}

#[test]
fn a_forge_that_does_not_know_the_request_stops_before_git() {
    let (repo, _, _) = feature_branch();
    assert_eq!(error(merge_base(repo.root(), 9, &Unknown)), "no request 9");
}

#[test]
fn unrelated_histories_are_refused() {
    let (repo, _, _) = feature_branch();
    repo.git(&["checkout", "-q", "--orphan", "other"]);
    repo.write("c.ts", "export const c = 1;\n").commit();
    let head = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let message = error(merge_base(repo.root(), 7, &request("main", &head)));
    assert!(message.contains("share no commit"), "{message}");
}

// --- the forge, from origin

#[test]
fn another_host_names_both_supported_ones_and_suggests_diff() {
    let (repo, _, _) = feature_branch();
    repo.git(&["remote", "add", "origin", "https://example.com/o/r.git"]);
    let message = error(checked_out(repo.root(), 7));
    assert!(
        message.contains("github.com") && message.contains("gitlab.com"),
        "{message}"
    );
    assert!(message.contains("--diff"), "{message}");
}

#[test]
fn no_origin_suggests_diff() {
    let (repo, _, _) = feature_branch();
    let message = error(checked_out(repo.root(), 7));
    assert!(
        message.contains("no `origin`") && message.contains("--diff"),
        "{message}"
    );
}

// --- the command

fn codeglance(repo: &TempRepo, path: &OsString, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .env("PATH", path)
        .current_dir(repo.root())
        .output()
        .unwrap()
}

fn path_with(first: &Path) -> OsString {
    let mut paths = vec![first.to_path_buf()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    std::env::join_paths(paths).unwrap()
}

/// A PATH holding git and nothing else of the user's: no `gh`, no `glab`.
fn path_with_only_git(dir: &Path) -> OsString {
    let git = String::from_utf8(Command::new("which").arg("git").output().unwrap().stdout).unwrap();
    std::os::unix::fs::symlink(git.trim(), dir.join("git")).unwrap();
    dir.into()
}

#[test]
fn pr_and_diff_together_or_neither_are_refused_by_the_parser() {
    let (repo, _, _) = feature_branch();
    let path = path_with(repo.root());
    for args in [
        &["review", "--pr", "7", "--diff", "HEAD"][..],
        &["review"][..],
    ] {
        let out = codeglance(&repo, &path, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    for number in ["0", "-1", "x", "7; ls"] {
        let out = codeglance(&repo, &path, &["review", "--pr", number]);
        assert_eq!(out.status.code(), Some(2), "{number}");
    }
}

#[test]
fn pr_reviews_the_same_as_diff_from_the_merge_base_on_github_and_gitlab() {
    for (url, tool, json) in [
        (
            "git@github.com:o/r.git",
            "gh",
            r#"{"baseRefName":"main","headRefOid":"HEAD"}"#,
        ),
        (
            "https://gitlab.com/o/r",
            "glab",
            r#"{"target_branch":"main","sha":"HEAD"}"#,
        ),
    ] {
        let (repo, base, head) = feature_branch();
        repo.git(&["remote", "add", "origin", url]);
        let bin = tempfile::tempdir().unwrap();
        script(
            bin.path(),
            tool,
            &format!("echo '{}'", json.replace("HEAD", &head)),
        );
        let path = path_with(bin.path());
        let by_pr = codeglance(&repo, &path, &["review", "--pr", "7"]);
        let by_diff = codeglance(&repo, &path, &["review", "--diff", &base]);
        assert!(
            by_pr.status.success(),
            "{}",
            String::from_utf8_lossy(&by_pr.stderr)
        );
        assert_eq!(by_pr.stdout, by_diff.stdout, "{tool}");
        assert!(
            String::from_utf8_lossy(&by_pr.stdout).contains("two"),
            "{tool}"
        );
    }
}

#[test]
fn pr_without_the_tool_on_the_path_says_how_to_install_it() {
    let (repo, _, _) = feature_branch();
    repo.git(&["remote", "add", "origin", "git@github.com:o/r.git"]);
    let bin = tempfile::tempdir().unwrap();
    let out = codeglance(
        &repo,
        &path_with_only_git(bin.path()),
        &["review", "--pr", "7"],
    );
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("install gh and run gh auth login"),
        "{stderr}"
    );
}

#[test]
fn pr_keeps_strict_and_its_exit_status() {
    let (repo, _, head) = feature_branch();
    repo.git(&["remote", "add", "origin", "git@github.com:o/r.git"]);
    let bin = tempfile::tempdir().unwrap();
    script(
        bin.path(),
        "gh",
        &format!("echo '{{\"baseRefName\":\"main\",\"headRefOid\":\"{head}\"}}'"),
    );
    let out = codeglance(
        &repo,
        &path_with(bin.path()),
        &["review", "--pr", "7", "--strict"],
    );
    assert_eq!(out.status.code(), Some(0));
}
