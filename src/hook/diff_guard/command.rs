//! The diff a Bash command prints whole, when it can be read: a
//! `git diff` or `git show` of revisions, or a `gh pr diff N`, that is the
//! only command of the line besides its `cd`s, with nothing after it in a
//! pipe and no redirection - under the directory the `cd`s moved to.
//!
//! Only listed options are read: one that is not on the list may run a
//! program (`--ext-diff`, `--output`, `-c`, `--exec`), print less than a
//! patch (`--stat`, `--name-only`), name paths (`--`) or change what is
//! printed in a way not measured, and the call is left alone.

use crate::shell::{self, Scope, Segment};
use std::path::{Path, PathBuf};

const GIT: &str = "git";
const GH: &str = "gh";
const NO_PAGER: &str = "--no-pager";
/// The option that names the repository of a pull request.
const REPO_OPTIONS: &[&str] = &["-R", "--repo"];

/// What git subcommands print a patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subcommand {
    Diff,
    Show,
}

impl Subcommand {
    pub fn name(self) -> &'static str {
        match self {
            Subcommand::Diff => "diff",
            Subcommand::Show => "show",
        }
    }
}

/// The options that change the patch or the revisions it is of, and only
/// so; the value after an `=` is the option's own. Everything else is left
/// alone: `--stat` and its kind print less than a patch, `--` names paths,
/// and the rest may run a program. None of the neutral options a diff is
/// measured with (`DIFF_OPTIONS`) is here with another value: a call that
/// names `--ignore-submodules` or `--submodule` would have git look into a
/// submodule under its own config, and is left alone.
const PATCH_OPTIONS: &[&str] = &[
    "--cached",
    "--staged",
    "--merge-base",
    "--first-parent",
    "-m",
    "-R",
    "-p",
    "--patch",
    "-w",
    "-b",
    "--ignore-all-space",
    "--ignore-space-change",
    "--ignore-space-at-eol",
    "--ignore-blank-lines",
    "-M",
    "--find-renames",
    "--no-renames",
    "--diff-filter",
    "--minimal",
    "--patience",
    "--histogram",
    "--diff-algorithm",
    "-W",
    "--function-context",
    "--unified",
    "--inter-hunk-context",
    "--color",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--word-diff",
    "--color-words",
    "--full-index",
    "--binary",
    "--abbrev",
    "--text",
    "-a",
    "--src-prefix",
    "--dst-prefix",
    "--no-prefix",
    "--format",
    "--pretty",
    "--oneline",
];
/// Short options with a number stuck to them: `-U5`, `-M90%`.
const NUMBERED_OPTIONS: &[char] = &['U', 'M'];
/// The options of `PATCH_OPTIONS` that change only how the patch is
/// printed, not what it changes, and that make git print a patch (or
/// colours, or a commit's header) beside a stat: they are left out when
/// the diff is measured.
const PRINTING_OPTIONS: &[&str] = &[
    "-p",
    "--patch",
    "--unified",
    "--inter-hunk-context",
    "-W",
    "--function-context",
    "--word-diff",
    "--color-words",
    "--color",
    "--binary",
    "--format",
    "--pretty",
    "--oneline",
];
/// The context option, `-U5`.
const CONTEXT_LETTER: char = 'U';

#[derive(Debug, PartialEq, Eq)]
pub struct GitDiff {
    pub dir: PathBuf,
    pub subcommand: Subcommand,
    /// The options and revisions, as the call gave them.
    pub args: Vec<String>,
}

impl GitDiff {
    /// The call's options and revisions that say what the patch changes,
    /// without those that only print it otherwise (`-U5`, `--color`).
    pub fn measured_args(&self) -> impl Iterator<Item = &String> {
        self.args.iter().filter(|arg| !printing(arg))
    }
}

/// Whether `arg` changes only how the patch is printed.
fn printing(arg: &str) -> bool {
    let name = arg.split('=').next().unwrap_or(arg);
    PRINTING_OPTIONS.contains(&name)
        || arg
            .strip_prefix('-')
            .is_some_and(|option| option.starts_with(CONTEXT_LETTER) && numbered(option))
}

#[derive(Debug, PartialEq, Eq)]
pub struct PrDiff {
    pub dir: PathBuf,
    pub number: String,
    /// `-R owner/name` when the call names a repository, else empty.
    pub repo: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Diff {
    Git(GitDiff),
    Pr(PrDiff),
}

impl Diff {
    /// Where the diff is taken: the event's cwd with the line's `cd`s.
    pub fn dir(&self) -> &Path {
        match self {
            Diff::Git(git) => &git.dir,
            Diff::Pr(pr) => &pr.dir,
        }
    }
}

/// The diff `command` prints whole, run from `cwd` (the `cd`s of the line
/// followed, `~` from `home`); `None` for any command that is not one
/// diff, or that this cannot read.
pub fn diff(command: &str, cwd: &Path, home: Option<&Path>) -> Option<Diff> {
    let command = shell::without_error_redirections(command);
    let segments = shell::segments(&command);
    let mut running = segments
        .iter()
        .enumerate()
        .filter(|(_, segment)| !blank(segment) && !changes_directory(segment));
    let (at, segment) = running.next()?;
    if running.next().is_some()
        || !shows_whole(&segments, at)
        || !shell::is_plain(&inner_tildes_plain(&segment.text))
    {
        return None;
    }
    let dir = shell::located(&segments, home)
        .into_iter()
        .find_map(|(place, dir)| (place == at).then_some(dir))?;
    let dir = cwd.join(dir);
    let words = shell::words(&segment.text);
    match words.first().map(String::as_str)? {
        GIT => git(&words[1..], dir).map(Diff::Git),
        GH => pr(&words[1..], dir).map(Diff::Pr),
        _ => None,
    }
}

/// The shell expands a `~` that starts a word only, so the `~` of `HEAD~2`
/// is text: written as a letter, for `is_plain`, which stops at any `~`.
fn inner_tildes_plain(text: &str) -> String {
    let mut previous = ' ';
    text.chars()
        .map(|c| {
            let kept = match c == '~' && !previous.is_whitespace() {
                true => '_',
                false => c,
            };
            previous = c;
            kept
        })
        .collect()
}

fn blank(segment: &Segment) -> bool {
    segment.text.trim().is_empty()
}

fn changes_directory(segment: &Segment) -> bool {
    shell::is_cd(segment)
}

/// Whether the segment's output goes to the screen as it is: no pipe takes
/// it, and it runs in the line itself. (No pipe feeds it: whatever feeds
/// it would be a second command of the line, or a `cd` that stops
/// `located`.)
fn shows_whole(segments: &[Segment], at: usize) -> bool {
    let next_pipes = segments.get(at + 1).is_some_and(|next| next.piped);
    !next_pipes && segments[at].scope == Scope::Line
}

fn git(words: &[String], dir: PathBuf) -> Option<GitDiff> {
    let words = words.strip_prefix(&[NO_PAGER.to_owned()]).unwrap_or(words);
    let (subcommand, args) = match words.split_first()? {
        (name, args) if name == "diff" => (Subcommand::Diff, args),
        (name, args) if name == "show" => (Subcommand::Show, args),
        _ => return None,
    };
    args.iter().all(|arg| keeps(arg, &dir)).then(|| GitDiff {
        dir,
        subcommand,
        args: args.to_vec(),
    })
}

/// Whether the argument leaves the output a whole patch of revisions that
/// can be measured.
fn keeps(arg: &str, dir: &Path) -> bool {
    let Some(option) = arg.strip_prefix('-') else {
        // A path that git would read as a file, or a blob (`HEAD:file`).
        return !arg.contains(':') && !dir.join(arg).exists();
    };
    let name = arg.split('=').next().unwrap_or(arg);
    PATCH_OPTIONS.contains(&name) || numbered(option)
}

/// `-U5`, `-M90%`: the letter and then a number only.
fn numbered(option: &str) -> bool {
    let mut chars = option.chars();
    chars.next().is_some_and(|c| NUMBERED_OPTIONS.contains(&c))
        && chars
            .as_str()
            .chars()
            .all(|c| c.is_ascii_digit() || c == '%')
}

fn pr(words: &[String], dir: PathBuf) -> Option<PrDiff> {
    let args = match words {
        [pr, diff, args @ ..] if pr == "pr" && diff == "diff" => args,
        _ => return None,
    };
    let mut number = None;
    let mut repo = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--patch" => {}
            option if option.starts_with("--color=") => {}
            option if REPO_OPTIONS.contains(&option) => {
                let value = args.next().filter(|value| !value.starts_with('-'))?;
                repo = vec![option.to_owned(), value.clone()];
            }
            option if option.starts_with("--repo=") => {
                repo = vec![option.to_owned()];
            }
            digits if digits.chars().all(|c| c.is_ascii_digit()) && !digits.is_empty() => {
                number.replace(digits.to_owned()).is_none().then_some(())?;
            }
            _ => return None,
        }
    }
    Some(PrDiff {
        dir,
        number: number?,
        repo,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(command: &str) -> Option<Diff> {
        diff(command, Path::new("/nowhere"), Some(Path::new("/home/me")))
    }

    fn git_of(command: &str) -> Option<GitDiff> {
        match read(command)? {
            Diff::Git(git) => Some(git),
            Diff::Pr(_) => None,
        }
    }

    #[test]
    fn a_diff_of_revisions_is_read_with_its_directory() {
        let git = git_of("cd sub && git diff main...HEAD -w").unwrap();
        assert_eq!(git.subcommand, Subcommand::Diff);
        assert_eq!(git.args, ["main...HEAD", "-w"]);
        assert_eq!(git.dir, Path::new("/nowhere/sub"));
        assert_eq!(
            git_of("git --no-pager show abc123 -U5").unwrap().args,
            ["abc123", "-U5"]
        );
        assert!(git_of("git diff 2>&1").is_some());
        assert_eq!(git_of("git diff HEAD~2").unwrap().args, ["HEAD~2"]);
        assert!(git_of("git diff ~/x").is_none());
    }

    #[test]
    fn what_only_prints_the_patch_otherwise_is_not_measured() {
        let git =
            git_of("git diff -U3 --unified=9 -p --color=always -W -w -M90% HEAD~1 HEAD").unwrap();
        let measured: Vec<&String> = git.measured_args().collect();
        assert_eq!(measured, ["-w", "-M90%", "HEAD~1", "HEAD"]);
        let shown = git_of("git show --format=%H --word-diff --binary HEAD").unwrap();
        assert_eq!(shown.measured_args().collect::<Vec<_>>(), ["HEAD"]);
    }

    /// A neutral option given another value by the call would win if the
    /// call were read: each one is off the list, or names the same value.
    #[test]
    fn no_neutral_option_can_be_given_another_value() {
        use crate::repo::neutral_git::DIFF_OPTIONS;
        for neutral in DIFF_OPTIONS {
            let name = neutral.split('=').next().unwrap();
            let listed = PATCH_OPTIONS.contains(&name);
            assert!(!listed || !neutral.contains('='), "{neutral}");
        }
    }

    #[test]
    fn a_pull_request_diff_is_read_with_its_number_and_repository() {
        let Some(Diff::Pr(pr)) = read("gh pr diff 42 -R me/repo --color=never") else {
            panic!("not read");
        };
        assert_eq!(
            (pr.number.as_str(), pr.repo),
            ("42", vec!["-R".into(), "me/repo".into()])
        );
        assert!(read("gh pr diff --repo=me/x 7").is_some());
    }

    #[test]
    fn a_command_that_does_more_or_prints_less_is_not_read() {
        for command in [
            "git diff main | head",
            "git diff main > out.patch",
            "git diff main && echo done",
            "echo a; git diff main",
            "git diff --stat",
            "git diff --name-only main",
            "git diff main -- src",
            "git diff main $(pwd)",
            "git diff --ext-diff",
            "git diff --output=x",
            "git diff --ext",
            "git diff --ignore-submodules=none HEAD",
            "git diff --ignore-submodules none",
            "git diff --ignore-submodules",
            "git diff --submodule=diff",
            "git diff --submodule",
            "git show --submodule=log HEAD",
            "git diff --textconv",
            "git diff --git-dir=x",
            "git diff --work-tree=x",
            "git -c core.pager=x diff",
            "git show HEAD:file",
            "git log -p",
            "(git diff main)",
            "cd - && git diff main",
            "gh pr diff 42 --name-only",
            "gh pr diff",
            "gh pr diff feature",
            "gh pr diff 4 5",
            "gh pr diff 42 --exec x",
            "gh pr diff 42 -R",
            "gh pr diff 42 -R --patch",
            "cd sub | git diff main",
            "git diff main | cd sub",
            "gh pr view 42",
            "echo $(git diff main)",
        ] {
            assert_eq!(read(command), None, "{command}");
        }
    }
}
