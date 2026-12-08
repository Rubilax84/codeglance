//! The commits a Bash command line makes, read without running anything:
//! each `git ... commit` of the line (`git -C dir commit`, after `cd`s and
//! `&&`), where it runs, and what it takes: the staged changes, the
//! tracked files' changes too (`-a`), the paths it names, and what a
//! `git add` before it in the line stages first.

use crate::shell::{self, Scope};
use std::path::{Path, PathBuf};

const GIT: &str = "git";
const COMMIT: &str = "commit";
const ADD: &str = "add";
/// The options of git itself that take the next word: `-C` moves.
const GIT_DIR_OPTION: &str = "-C";
const GIT_VALUED: &[&str] = &["-c", "--git-dir", "--work-tree", "--namespace"];
/// `git commit`'s options that take the next word as their value.
const COMMIT_VALUED: &[&str] = &[
    "-m",
    "--message",
    "-F",
    "--file",
    "-C",
    "--reuse-message",
    "-c",
    "--reedit-message",
    "-t",
    "--template",
    "--author",
    "--date",
    "--fixup",
    "--squash",
    "--cleanup",
    "--trailer",
    "--pathspec-from-file",
];
const COMMIT_ALL: &[&str] = &["--all"];
/// `git add`'s options that stage every tracked file's changes.
const ADD_ALL: &[&str] = &["-A", "--all", "-u", "--update"];
const ADD_VALUED: &[&str] = &["--pathspec-from-file"];
/// Short options whose value is the rest of the cluster or the next word,
/// and those whose value, if any, is only the rest of the cluster.
const SHORT_VALUED: &[char] = &['m', 'F', 'C', 'c', 't'];
const SHORT_ATTACHED: &[char] = &['u', 'S'];
const END_OF_OPTIONS: &str = "--";

/// What one diff of a commit is: the working tree's against the last
/// commit, of `paths` when it names any, or the staged changes.
#[derive(Debug, PartialEq, Eq)]
pub enum Take {
    Staged,
    Worktree(Vec<String>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Commit {
    /// Where git runs it, absolute when the line starts at an absolute
    /// directory.
    pub dir: PathBuf,
    /// `-a`, or a `git add -A` before it: every tracked file's changes.
    pub all: bool,
    /// The paths it commits as they are in the working tree (absolute).
    pub paths: Vec<String>,
    /// The paths a `git add` before it stages (absolute).
    pub added: Vec<String>,
}

impl Commit {
    /// The diffs that together hold all it takes.
    pub fn takes(&self) -> Vec<Take> {
        if self.all {
            return vec![Take::Worktree(Vec::new())];
        }
        if !self.paths.is_empty() {
            return vec![Take::Worktree(self.paths.clone())];
        }
        match self.added.is_empty() {
            true => vec![Take::Staged],
            false => vec![Take::Staged, Take::Worktree(self.added.clone())],
        }
    }
}

/// One git command of the line that matters to a commit.
enum Step {
    Add { all: bool, paths: Vec<String> },
    Commit(Commit),
}

/// Every commit of `command` run from `cwd` (`~` from `home`), in order;
/// none for a line that makes none, or one whose `cd` cannot be followed.
pub fn commits(command: &str, cwd: &Path, home: Option<&Path>) -> Vec<Commit> {
    let segments = shell::segments(&shell::without_error_redirections(command));
    let mut staged = (false, Vec::new());
    let mut commits = Vec::new();
    for (at, dir) in shell::located(&segments, home) {
        if segments[at].scope == Scope::Captured {
            continue;
        }
        match step(&shell::words(&segments[at].text), cwd.join(dir)) {
            Some(Step::Add { all, paths }) => {
                staged.0 |= all;
                staged.1.extend(paths);
            }
            Some(Step::Commit(mut commit)) => {
                let (all, added) = std::mem::take(&mut staged);
                commit.all |= all;
                commit.added = added;
                commits.push(commit);
            }
            None => {}
        }
    }
    commits
}

fn step(words: &[String], mut dir: PathBuf) -> Option<Step> {
    let (program, rest) = shell::command(words).split_first()?;
    if shell::program(program) != GIT {
        return None;
    }
    let mut rest = rest.iter();
    let subcommand = loop {
        let word = rest.next()?;
        match word.as_str() {
            GIT_DIR_OPTION => dir.push(rest.next()?),
            name @ (COMMIT | ADD) => break name,
            valued if GIT_VALUED.contains(&valued) => {
                rest.next()?;
            }
            option if option.starts_with('-') => {}
            _ => return None,
        }
    };
    let args: Vec<&String> = rest.collect();
    Some(match subcommand {
        COMMIT => Step::Commit(commit(&args, dir)),
        _ => add(&args, &dir),
    })
}

fn commit(args: &[&String], dir: PathBuf) -> Commit {
    let mut commit = Commit {
        all: false,
        paths: Vec::new(),
        added: Vec::new(),
        dir,
    };
    let mut args = args.iter();
    while let Some(word) = args.next() {
        match word.as_str() {
            END_OF_OPTIONS => commit
                .paths
                .extend(args.by_ref().map(|path| absolute(&commit.dir, path))),
            all if COMMIT_ALL.contains(&all) => commit.all = true,
            valued if COMMIT_VALUED.contains(&valued) => {
                args.next();
            }
            long if long.starts_with("--") => {}
            short if short.starts_with('-') && short.len() > 1 => {
                let (all, takes_next) = cluster(&short[1..]);
                commit.all |= all;
                if takes_next {
                    args.next();
                }
            }
            path => commit.paths.push(absolute(&commit.dir, path)),
        }
    }
    commit
}

fn add(args: &[&String], dir: &Path) -> Step {
    let mut all = false;
    let mut paths = Vec::new();
    let mut args = args.iter();
    while let Some(word) = args.next() {
        match word.as_str() {
            END_OF_OPTIONS => paths.extend(args.by_ref().map(|path| absolute(dir, path))),
            every if ADD_ALL.contains(&every) => all = true,
            valued if ADD_VALUED.contains(&valued) => {
                args.next();
            }
            option if option.starts_with('-') => {}
            path => paths.push(absolute(dir, path)),
        }
    }
    Step::Add {
        all: all && paths.is_empty(),
        paths,
    }
}

fn absolute(dir: &Path, path: &str) -> String {
    dir.join(path).to_string_lossy().into_owned()
}

/// What a cluster of short options (`am`, `a`, `mfix`) says: whether it
/// holds `-a` before any value, and whether its value is the next word.
fn cluster(flags: &str) -> (bool, bool) {
    let mut all = false;
    for (at, flag) in flags.char_indices() {
        if flag == 'a' {
            all = true;
        } else if SHORT_VALUED.contains(&flag) {
            return (all, at + flag.len_utf8() == flags.len());
        } else if SHORT_ATTACHED.contains(&flag) {
            return (all, false);
        }
    }
    (all, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(command: &str) -> Vec<Commit> {
        commits(command, Path::new("/repo"), Some(Path::new("/home/me")))
    }

    fn one(dir: &str) -> Commit {
        Commit {
            dir: PathBuf::from(dir),
            all: false,
            paths: Vec::new(),
            added: Vec::new(),
        }
    }

    fn strings(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn a_commit_is_found_where_it_runs_whatever_comes_before_it() {
        assert_eq!(read("git commit -m 'fix commit'"), [one("/repo")]);
        assert_eq!(read("git -C sub commit -m x"), [one("/repo/sub")]);
        assert_eq!(
            read("git -C /other -c a=b --no-pager commit"),
            [one("/other")]
        );
        assert_eq!(read("cd sub && git commit -m x"), [one("/repo/sub")]);
        assert_eq!(
            read("LC_ALL=C /usr/bin/git commit -q -m x; git commit --amend --no-edit"),
            [one("/repo"), one("/repo")]
        );
    }

    #[test]
    fn what_a_git_add_before_it_stages_is_taken_too_once() {
        assert_eq!(
            read("git add x.ts -- y.ts && git commit -m x && git commit --amend"),
            [
                Commit {
                    added: strings(&["/repo/x.ts", "/repo/y.ts"]),
                    ..one("/repo")
                },
                one("/repo")
            ]
        );
        assert_eq!(
            read("git add -A && git commit -m x"),
            [Commit {
                all: true,
                ..one("/repo")
            }]
        );
        assert_eq!(
            read("git add -u sub && git commit -m x")[0].added,
            strings(&["/repo/sub"]),
            "-u of a path stages that path"
        );
        assert_eq!(
            read("git add a.ts && git commit -m x")[0].takes(),
            [Take::Staged, Take::Worktree(strings(&["/repo/a.ts"]))]
        );
    }

    #[test]
    fn all_and_the_named_paths_are_what_it_takes_from_the_working_tree() {
        for all in [
            "git commit -am x",
            "git commit -a -m x",
            "git commit --all -m x",
            "git commit -qam x",
        ] {
            let commit = &read(all)[0];
            assert!(commit.all, "{all}");
            assert_eq!(commit.takes(), [Take::Worktree(Vec::new())], "{all}");
        }
        for staged in [
            "git commit -m a",
            "git commit -mall",
            "git commit -uall",
            "git commit -F msg.txt",
        ] {
            assert_eq!(read(staged), [one("/repo")], "{staged}");
            assert_eq!(read(staged)[0].takes(), [Take::Staged], "{staged}");
        }
        let named = &read("git commit -m x src/a.ts -- b.ts -c")[0];
        assert_eq!(
            named.paths,
            strings(&["/repo/src/a.ts", "/repo/b.ts", "/repo/-c"])
        );
        assert_eq!(named.takes(), [Take::Worktree(named.paths.clone())]);
    }

    #[test]
    fn a_line_that_makes_no_commit_has_none() {
        for none in [
            "git log --grep commit",
            "echo commit",
            "git commit-tree HEAD^{tree}",
            "git status && echo 'git commit'",
            "gh pr create --title commit",
            "echo $(git commit -m x)",
            "cd - && git commit -m x",
            "git -C",
            "git add -A",
        ] {
            assert_eq!(read(none), [], "{none}");
        }
    }
}
