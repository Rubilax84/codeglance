//! The one way codeglance starts git: with nothing a repository's own
//! configuration names run on the way. Git runs on any folder an agent
//! reads, greps, diffs or commits in, a downloaded one included, and a
//! `.git/config` can name a program for git to run on reading the index
//! (`core.fsmonitor`), on hashing a file (a clean or process filter), on
//! showing a commit (`gpg.program`, through `log.showSignature`), on paging,
//! in a diff as the diff itself or a text conversion, as a hook (on an index
//! write), and as the upload-pack of a promisor remote that git would fetch
//! a missing object from (`remote.<name>.uploadpack`).

use crate::process::{self, Failure};
use crate::shown::echoed;
use anyhow::{Result, bail};
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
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
/// and no text conversion, whatever the attributes name, and no git started
/// in a submodule. Asking whether one is dirty starts git in it, under its
/// own config, whose filters were never listed here, and showing its
/// history or diff (`diff.submodule=diff`) runs its `diff.external`. With
/// `dirty` git only reads which commit a submodule is at, as it does with
/// `all` too, and a moved one is still seen. Placed after anything a caller
/// gave, so these win.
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
/// What would point git at another repository, working tree, index or
/// object store than the folder it is run in: set by a caller (a git hook
/// codeglance runs under, a shell that exported one), it made every answer
/// about another tree, or empty. Each is removed.
const REDIRECTING: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
];
/// The keys of a filter driver that name a program.
const FILTER_PROGRAMS: [&str; 3] = ["clean", "smudge", "process"];
/// The section every filter driver's keys are in, as git prints it.
const FILTER_SECTION: &[u8] = b"filter.";
/// How long listing the configuration may take: one that never ends to be
/// read (an include that is a FIFO) is refused with the command.
const FILTERS_TIMEOUT: Duration = Duration::from_secs(4);

/// `program` (git, or a stand-in in tests) run in `dir`, neutral: every
/// filter driver the configuration git reads names is emptied, which git
/// takes as no filter, and made optional, since git refuses to go on
/// without a required one. Settings passed through the environment are
/// kept: the emptied filters are added after them.
///
/// Fails, and nothing is run, when the configuration cannot be listed in
/// time: a driver not listed is one that runs.
pub fn command(program: &OsStr, dir: &Path) -> Result<Command> {
    let drivers = filters(program, dir, FILTERS_TIMEOUT)?;
    let mut git = bare(program, dir);
    let from = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|count| count.parse::<usize>().ok())
        .unwrap_or(0);
    let neutral: Vec<(OsString, &str)> = drivers
        .iter()
        .flat_map(|driver| {
            FILTER_PROGRAMS
                .iter()
                .map(move |key| (config_key(driver, key), ""))
                .chain([(config_key(driver, "required"), "false")])
        })
        .collect();
    for (i, (key, value)) in neutral.iter().enumerate() {
        git.env(format!("GIT_CONFIG_KEY_{}", from + i), key)
            .env(format!("GIT_CONFIG_VALUE_{}", from + i), value);
    }
    git.env("GIT_CONFIG_COUNT", (from + neutral.len()).to_string());
    Ok(git)
}

/// Git in `dir`, and only there, with the options no configuration is
/// read for.
fn bare(program: &OsStr, dir: &Path) -> Command {
    let mut git = Command::new(program);
    for name in REDIRECTING {
        git.env_remove(name);
    }
    git.arg("-C")
        .arg(dir)
        .args(NEUTRAL)
        .envs(ENVIRONMENT)
        .stdin(Stdio::null());
    git
}

/// The filter drivers of every configuration git reads in `dir`, every
/// key listed and none matched by a pattern, so no name is left out for
/// what it is spelled with.
fn filters(program: &OsStr, dir: &Path, limit: Duration) -> Result<BTreeSet<Vec<u8>>> {
    let mut config = bare(program, dir);
    config.args(["config", "--list", "--name-only", "-z"]);
    let ended = match process::run_to_end(config, limit) {
        Ok(ended) => ended,
        Err(Failure::TimedOut) => bail!(
            "git's configuration took over {} s to list, so git is not run: \
             a filter it names could run",
            limit.as_secs_f32()
        ),
        Err(Failure::NotStarted | Failure::Failed) => bail!("running git (is it installed?)"),
    };
    if !ended.success {
        bail!(
            "git's configuration could not be listed, so git is not run: {}",
            echoed(String::from_utf8_lossy(&ended.stderr).trim())
        );
    }
    Ok(drivers(&ended.stdout))
}

/// The drivers among `keys`, NUL-separated as `git config --list -z`
/// prints them: the name between `filter.` and the last dot, whatever
/// bytes it holds, an empty one and one with dots in it too.
fn drivers(keys: &[u8]) -> BTreeSet<Vec<u8>> {
    keys.split(|byte| *byte == 0)
        .filter_map(|key| key.strip_prefix(FILTER_SECTION))
        .filter_map(|rest| Some(rest[..rest.iter().rposition(|byte| *byte == b'.')?].to_vec()))
        .collect()
}

/// `filter.<driver>.<key>`, the driver's bytes as they are.
fn config_key(driver: &[u8], key: &str) -> OsString {
    let mut bytes = FILTER_SECTION.to_vec();
    bytes.extend_from_slice(driver);
    bytes.push(b'.');
    bytes.extend_from_slice(key.as_bytes());
    os_string(bytes)
}

#[cfg(unix)]
fn os_string(bytes: Vec<u8>) -> OsString {
    std::os::unix::ffi::OsStringExt::from_vec(bytes)
}

/// Elsewhere a name that is not UTF-8 cannot be passed as it is.
#[cfg(not(unix))]
fn os_string(bytes: Vec<u8>) -> OsString {
    String::from_utf8_lossy(&bytes).into_owned().into()
}

#[cfg(test)]
mod tests;
