//! The one way codeglance starts git: with nothing a repository's own
//! configuration names run on the way. Git runs on any folder an agent
//! reads, greps, diffs or commits in, a downloaded one included, and a
//! `.git/config` can name a program for git to run on reading the index
//! (`core.fsmonitor`), on hashing a file (a clean or process filter), on
//! showing a commit (`gpg.program`, through `log.showSignature`), on paging,
//! in a diff as the diff itself or a text conversion, as a hook (on an index
//! write), and as the upload-pack of a promisor remote that git would fetch
//! a missing object from (`remote.<name>.uploadpack`).

use crate::process;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Before every subcommand: no file system monitor, no signature checked,
/// no hook (a refresh of the index runs `post-index-change`), and no pager
/// (git starts one only on a terminal, never here, but the configured one is
/// a program too).
const NEUTRAL: &[&str] = &[
    "--no-pager",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "log.showSignature=false",
    "-c",
    "core.hooksPath=/dev/null",
];
/// After a subcommand that prints a diff (`diff`, `show`): no external diff
/// and no text conversion, whatever the attributes name, and no look into a
/// submodule's working tree or history, either of which starts git there
/// under the submodule's own config (`diff.submodule=diff` would diff it
/// with its `diff.external`).
pub const DIFF_OPTIONS: &[&str] = &[
    "--no-ext-diff",
    "--no-textconv",
    "--ignore-submodules=dirty",
    "--submodule=short",
];
/// What git is told through its environment: not to write to the
/// repository (the index refresh), never to fetch an object it lacks from a
/// promisor remote, and to allow no transport at all, which the
/// repository's config cannot widen again (a `protocol.<name>.allow` of its
/// own would override a `-c protocol.allow=never`).
const ENVIRONMENT: [(&str, &str); 3] = [
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_NO_LAZY_FETCH", "1"),
    ("GIT_ALLOW_PROTOCOL", ""),
];
/// The keys of a filter driver that name a program.
const FILTER_PROGRAMS: [&str; 3] = ["clean", "smudge", "process"];
/// How long listing the filters may take: a config that never ends to be
/// read (a FIFO) is no filter listed, and the command then fails the same.
const FILTERS_TIMEOUT: Duration = Duration::from_secs(4);

/// `program` (git, or a stand-in in tests) run in `dir`, neutral: every
/// filter the repository configures is emptied, which git takes as no
/// filter, and made optional, since git refuses to go on without a
/// required one. Settings passed through the environment are kept: the
/// emptied filters are added after them.
pub fn command(program: &OsStr, dir: &Path) -> Command {
    let mut git = bare(program, dir);
    let from = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|count| count.parse::<usize>().ok())
        .unwrap_or(0);
    let neutral: Vec<(String, &str)> = filters(program, dir)
        .iter()
        .flat_map(|filter| {
            FILTER_PROGRAMS
                .iter()
                .map(move |program| (format!("{filter}.{program}"), ""))
                .chain([(format!("{filter}.required"), "false")])
        })
        .collect();
    for (i, (key, value)) in neutral.iter().enumerate() {
        git.env(format!("GIT_CONFIG_KEY_{}", from + i), key)
            .env(format!("GIT_CONFIG_VALUE_{}", from + i), value);
    }
    git.env("GIT_CONFIG_COUNT", (from + neutral.len()).to_string());
    git
}

/// Git in `dir` with the options no configuration is read for.
fn bare(program: &OsStr, dir: &Path) -> Command {
    let mut git = Command::new(program);
    git.arg("-C")
        .arg(dir)
        .args(NEUTRAL)
        .envs(ENVIRONMENT)
        .stdin(Stdio::null());
    git
}

/// The filter drivers configured at any level, as `filter.<name>`.
fn filters(program: &OsStr, dir: &Path) -> BTreeSet<String> {
    let mut config = bare(program, dir);
    config.args([
        "config",
        "--name-only",
        "-z",
        "--get-regexp",
        r"^filter\..+\.(clean|smudge|process|required)$",
    ]);
    let keys = process::output(config, FILTERS_TIMEOUT).unwrap_or_default();
    super::git::records(keys.as_bytes())
        .filter_map(|key| key.rsplit_once('.'))
        .map(|(filter, _)| filter.to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "git {args:?}");
    }

    /// No transport is allowed, and the repository's own
    /// `protocol.file.allow` does not allow one again: whatever would make
    /// git fetch, the program a remote names never runs.
    #[test]
    fn no_remote_is_reached_whatever_the_repository_allows() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        let mark = root.join("served");
        let serve = format!("touch '{}'; false", mark.display());
        let url = root.display().to_string();
        git(root, &["config", "remote.origin.url", &url]);
        git(root, &["config", "remote.origin.uploadpack", &serve]);
        git(root, &["config", "protocol.file.allow", "always"]);
        let mut plain = Command::new("git");
        plain.args(["-C", &url, "fetch", "-q", "origin"]);
        let _ = process::output(plain, Duration::from_secs(10));
        assert!(mark.exists(), "git itself runs it");
        std::fs::remove_file(&mark).unwrap();
        let mut neutral = command(OsStr::new("git"), root);
        neutral.args(["fetch", "-q", "origin"]);
        let _ = process::output(neutral, Duration::from_secs(10));
        assert!(!mark.exists());
    }

    /// A program that only marks it ran, at `path`, leaving `mark`.
    fn trap(path: &Path, mark: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Hooks are a layer of their own: even a command that does write,
    /// which no reading command here is, runs none of the repository's.
    #[test]
    fn no_hook_the_repository_holds_ever_runs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        let mark = root.join("hooked");
        trap(&root.join(".git/hooks/pre-commit"), &mark);
        let commit = ["commit", "-q", "--allow-empty", "-m", "x"];
        git(root, &commit);
        assert!(mark.exists(), "git itself runs it");
        std::fs::remove_file(&mark).unwrap();
        let mut neutral = command(OsStr::new("git"), root);
        neutral
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(commit);
        let _ = process::output(neutral, Duration::from_secs(10));
        assert!(!mark.exists());
    }

    /// Lazy fetching is refused on its own, apart from the transports: with
    /// a transport allowed again, an object a partial clone lacks is still
    /// not asked of its promisor remote.
    #[test]
    fn a_missing_object_is_not_fetched_even_where_a_transport_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        std::fs::write(root.join("a"), "a\n").unwrap();
        git(root, &["add", "a"]);
        git(root, &["commit", "-q", "-m", "x"]);
        let mut name = Command::new("git");
        name.arg("-C").arg(root).args(["rev-parse", "HEAD:a"]);
        let blob = process::output(name, Duration::from_secs(10)).unwrap();
        let blob = blob.trim();
        let mark = root.join("served");
        let serve = format!("touch '{}'; false", mark.display());
        let url = root.display().to_string();
        for (key, value) in [
            ("extensions.partialClone", "origin"),
            ("remote.origin.url", url.as_str()),
            ("remote.origin.promisor", "true"),
            ("remote.origin.uploadpack", serve.as_str()),
        ] {
            git(root, &["config", key, value]);
        }
        let object = root.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
        std::fs::remove_file(object).unwrap();
        let mut plain = Command::new("git");
        plain.arg("-C").arg(root).args(["cat-file", "-t", blob]);
        let _ = process::output(plain, Duration::from_secs(10));
        assert!(mark.exists(), "git itself runs it");
        std::fs::remove_file(&mark).unwrap();
        let mut neutral = command(OsStr::new("git"), root);
        neutral
            .env("GIT_ALLOW_PROTOCOL", "file")
            .args(["cat-file", "-t", blob]);
        let _ = process::output(neutral, Duration::from_secs(10));
        assert!(!mark.exists());
    }
}
