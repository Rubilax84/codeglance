//! The one way codeglance starts git: with nothing a repository's own
//! configuration names run on the way. Git runs on any folder an agent
//! reads, greps, diffs or commits in, a downloaded one included, and a
//! `.git/config` can name a program for git to run on reading the index
//! (`core.fsmonitor`), on hashing a file (a clean or process filter), on
//! showing a commit (`gpg.program`, through `log.showSignature`), on paging
//! and, in a diff, as the diff itself or a text conversion.

use crate::process;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Before every subcommand: no file system monitor, no signature checked,
/// and no pager (git starts one only on a terminal, never here, but the
/// configured one is a program too).
const NEUTRAL: &[&str] = &[
    "--no-pager",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "log.showSignature=false",
];
/// After a subcommand that prints a diff (`diff`, `show`): no external diff
/// and no text conversion, whatever the attributes name, and no look into a
/// submodule's working tree, which would start git there under its config.
pub const DIFF_OPTIONS: &[&str] = &[
    "--no-ext-diff",
    "--no-textconv",
    "--ignore-submodules=dirty",
];
/// Git is told not to write to the repository (the index refresh).
const NO_OPTIONAL_LOCKS: (&str, &str) = ("GIT_OPTIONAL_LOCKS", "0");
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
        .env(NO_OPTIONAL_LOCKS.0, NO_OPTIONAL_LOCKS.1)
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
