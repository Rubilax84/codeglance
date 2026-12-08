//! The commits a Bash command line makes, read without running anything
//! (a `--pathspec-from-file` aside, read as a list of paths): each
//! `git ... commit` of the line (`git -C dir commit`, after `cd`s and
//! `&&`), where it runs, and what it takes: the staged changes, the
//! tracked files' changes too (`-a`), the paths it names (with the staged
//! changes too under `-i`), and what a `git add` before it in the line
//! stages first, new files included.

use super::commit::Commit;
use super::pathspec;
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
];
const COMMIT_ALL: &[&str] = &["--all"];
/// `git commit -i`: the paths it names with the staged changes.
const COMMIT_INCLUDE: &[&str] = &["--include"];
const ALL_FLAG: char = 'a';
const INCLUDE_FLAG: char = 'i';
/// `git add`'s options that stage every tracked file's changes, and those
/// that stage every file's, new ones too.
const ADD_TRACKED: &[&str] = &["-u", "--update"];
const ADD_TRACKED_FLAG: char = 'u';
const ADD_EVERY_FLAG: char = 'A';
const ADD_EVERY: &[&str] = &["-A", "--all"];
/// Short options whose value is the rest of the cluster or the next word,
/// and those whose value, if any, is only the rest of the cluster.
const SHORT_VALUED: &[char] = &['m', 'F', 'C', 'c', 't'];
const SHORT_ATTACHED: &[char] = &['u', 'S'];
/// The variable a path may start from: the directory the command runs in.
const PWD: &str = "PWD";
const END_OF_OPTIONS: &str = "--";

/// One git command of the line that matters to a commit: a `git add`
/// stages the tracked files' changes (`-u`), every file's (`-A`) or those
/// of its paths.
enum Step {
    Add {
        tracked: bool,
        every: bool,
        paths: Vec<String>,
    },
    Commit(Commit),
}

/// Every commit of `command` run from `cwd` (`~` from `home`), in order;
/// none for a line that makes none, or one whose `cd` cannot be followed.
pub fn commits(command: &str, cwd: &Path, home: Option<&Path>) -> Vec<Commit> {
    let segments = shell::segments(&shell::without_error_redirections(command));
    let mut staged = (false, false, Vec::new());
    let mut commits = Vec::new();
    for (at, dir) in shell::located(&segments, home) {
        if segments[at].scope == Scope::Captured {
            continue;
        }
        let dir = cwd.join(dir);
        let pwd = dir.components().collect::<PathBuf>();
        let words = shell::words_expanding(&segments[at].text, PWD, &pwd.to_string_lossy());
        match step(&words, dir) {
            Some(Step::Add {
                tracked,
                every,
                paths,
            }) => {
                staged.0 |= tracked;
                staged.1 |= every;
                staged.2.extend(paths);
            }
            Some(Step::Commit(mut commit)) => {
                let (tracked, every, added) = std::mem::take(&mut staged);
                commit.all |= tracked;
                commit.added_every = every;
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
        include: false,
        paths: Vec::new(),
        added: Vec::new(),
        added_every: false,
        unknown: false,
        dir,
    };
    let mut list = pathspec::List::default();
    let mut args = args.iter();
    while let Some(word) = args.next() {
        if list.reads(word, &mut args) {
            continue;
        }
        match word.as_str() {
            END_OF_OPTIONS => commit
                .paths
                .extend(args.by_ref().map(|path| absolute(&commit.dir, path))),
            all if COMMIT_ALL.contains(&all) => commit.all = true,
            include if COMMIT_INCLUDE.contains(&include) => commit.include = true,
            valued if COMMIT_VALUED.contains(&valued) => {
                args.next();
            }
            long if long.starts_with("--") => {}
            short if short.starts_with('-') && short.len() > 1 => {
                let flags = cluster(&short[1..]);
                commit.all |= flags.contains(&ALL_FLAG);
                commit.include |= flags.contains(&INCLUDE_FLAG);
                if flags.takes_next {
                    args.next();
                }
            }
            path => commit.paths.push(absolute(&commit.dir, path)),
        }
    }
    match list.paths(&commit.dir) {
        Some(paths) => {
            let paths = paths.iter().map(|path| absolute(&commit.dir, path));
            commit.paths.extend(paths.collect::<Vec<_>>());
        }
        None => commit.unknown = true,
    }
    commit
}

fn add(args: &[&String], dir: &Path) -> Step {
    let (mut tracked, mut every) = (false, false);
    let mut paths = Vec::new();
    let mut list = pathspec::List::default();
    let mut args = args.iter();
    while let Some(word) = args.next() {
        if list.reads(word, &mut args) {
            continue;
        }
        match word.as_str() {
            END_OF_OPTIONS => paths.extend(args.by_ref().map(|path| absolute(dir, path))),
            option if ADD_TRACKED.contains(&option) => tracked = true,
            option if ADD_EVERY.contains(&option) => every = true,
            option if option.starts_with("--") => {}
            short if short.starts_with('-') && short.len() > 1 => {
                tracked |= short.contains(ADD_TRACKED_FLAG);
                every |= short.contains(ADD_EVERY_FLAG);
            }
            path => paths.push(absolute(dir, path)),
        }
    }
    // A list it cannot read stages what nobody can say: nothing is counted.
    let listed = list.paths(dir).unwrap_or_default();
    paths.extend(listed.iter().map(|path| absolute(dir, path)));
    Step::Add {
        tracked: tracked && paths.is_empty(),
        every: every && paths.is_empty(),
        paths,
    }
}

/// `path` from `dir`. `$PWD`, the one variable whose value is known here,
/// was expanded with the words.
fn absolute(dir: &Path, path: &str) -> String {
    dir.join(path).to_string_lossy().into_owned()
}

struct Cluster {
    flags: Vec<char>,
    takes_next: bool,
}

impl Cluster {
    fn contains(&self, flag: &char) -> bool {
        self.flags.contains(flag)
    }
}

fn cluster(given: &str) -> Cluster {
    let mut flags = Vec::new();
    for (at, flag) in given.char_indices() {
        if SHORT_VALUED.contains(&flag) {
            let takes_next = at + flag.len_utf8() == given.len();
            return Cluster { flags, takes_next };
        } else if SHORT_ATTACHED.contains(&flag) {
            break;
        }
        flags.push(flag);
    }
    Cluster {
        flags,
        takes_next: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook::commit_guard::commit::Take;

    fn read(command: &str) -> Vec<Commit> {
        commits(command, Path::new("/repo"), Some(Path::new("/home/me")))
    }

    fn one(dir: &str) -> Commit {
        Commit {
            dir: PathBuf::from(dir),
            all: false,
            include: false,
            paths: Vec::new(),
            added: Vec::new(),
            added_every: false,
            unknown: false,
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
                added_every: true,
                ..one("/repo")
            }]
        );
        assert_eq!(
            read("git add -A && git commit -m x")[0].takes(),
            [Take::Worktree(Vec::new()), Take::Untracked],
            "-A stages new files too"
        );
        assert_eq!(
            read("git add -u && git commit -m x")[0].takes(),
            [Take::Worktree(Vec::new())],
            "-u only the tracked ones"
        );
        assert_eq!(
            read("git add new.ts && git commit -am x")[0].takes(),
            [
                Take::Worktree(Vec::new()),
                Take::Worktree(strings(&["/repo/new.ts"]))
            ]
        );
        for of_a_path in [
            "git add -u sub && git commit -m x",
            "git add -A sub && git commit",
        ] {
            assert_eq!(
                read(of_a_path)[0].takes(),
                [Take::Staged, Take::Worktree(strings(&["/repo/sub"]))],
                "{of_a_path} stages that path"
            );
        }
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
        let named = &read("git add x.ts && git commit -m x src/a.ts -- b.ts -c")[0];
        assert_eq!(
            named.paths,
            strings(&["/repo/src/a.ts", "/repo/b.ts", "/repo/-c"])
        );
        assert_eq!(named.takes(), [Take::Worktree(named.paths.clone())]);
    }

    #[test]
    fn with_include_the_named_paths_are_taken_with_the_staged_changes() {
        for include in [
            "git commit -i a.ts -m x",
            "git commit --include -m x a.ts",
            "git commit -im x a.ts",
            "git commit -qi a.ts",
        ] {
            let commit = &read(include)[0];
            assert!(commit.include, "{include}");
            assert_eq!(
                commit.takes(),
                [Take::Staged, Take::Worktree(strings(&["/repo/a.ts"]))],
                "{include}"
            );
        }
        assert_eq!(
            read("git add b.ts && git commit -i a.ts")[0].takes(),
            [
                Take::Staged,
                Take::Worktree(strings(&["/repo/a.ts"])),
                Take::Worktree(strings(&["/repo/b.ts"]))
            ]
        );
        assert!(!read("git commit -m i a.ts")[0].include, "a message");
    }

    #[test]
    fn a_short_option_cluster_of_add_is_split_like_commits_are() {
        for cluster in ["-Av", "-vA", "-fA", "-A"] {
            let line = format!("git add {cluster} && git commit -m x");
            assert!(read(&line)[0].added_every, "{cluster}");
        }
        for cluster in ["-uv", "-fu", "-u"] {
            let line = format!("git add {cluster} && git commit -m x");
            let commit = &read(&line)[0];
            assert!(commit.all && !commit.added_every, "{cluster}");
        }
        let plain = &read("git add -vf x.ts && git commit -m x")[0];
        assert!(!plain.all && !plain.added_every, "no -u, no -A");
        assert_eq!(plain.added, strings(&["/repo/x.ts"]));
    }

    #[test]
    fn pwd_in_a_path_is_the_directory_the_command_runs_in_and_no_other_variable() {
        let added = |line: &str| read(line)[0].added.clone();
        let line = |path: &str| format!("git add {path} && git commit -m x");
        assert_eq!(added(&line("\"$PWD/b.ts\"")), strings(&["/repo/b.ts"]));
        assert_eq!(added(&line("\"${PWD}/b.ts\"")), strings(&["/repo/b.ts"]));
        assert_eq!(added(&line("$PWD")), strings(&["/repo"]));
        assert_eq!(
            added("cd sub && git add \"$PWD/b.ts\" && git commit -m x"),
            strings(&["/repo/sub/b.ts"]),
            "after a cd"
        );
        assert_eq!(
            added(&line("\"$PWDX/b.ts\"")),
            strings(&["/repo/$PWDX/b.ts"])
        );
        assert_eq!(added(&line("'$HOME/b.ts'")), strings(&["/repo/$HOME/b.ts"]));
        assert_eq!(
            added(&line("'$PWD/b.ts'")),
            strings(&["/repo/$PWD/b.ts"]),
            "single quotes keep it a name"
        );
        assert_eq!(
            added(&line("$PWD/b.ts")),
            strings(&["/repo/b.ts"]),
            "unquoted"
        );
    }

    #[test]
    fn pwd_after_git_c_is_the_directory_the_command_runs_in() {
        let dir = |line: &str| read(line)[0].dir.clone();
        assert_eq!(dir("git -C \"$PWD\" commit -m x"), PathBuf::from("/repo"));
        assert_eq!(
            dir("git -C \"${PWD}/sub\" commit -m x"),
            PathBuf::from("/repo/sub")
        );
        assert_eq!(
            dir("cd sub && git -C \"$PWD\" commit -m x"),
            PathBuf::from("/repo/sub")
        );
        assert_eq!(
            dir("git -C '$PWD' commit -m x"),
            PathBuf::from("/repo/$PWD"),
            "single quotes"
        );
        let added = &read("git -C \"$PWD\" add a.ts && git commit -m x")[0].added;
        assert_eq!(added, &strings(&["/repo/a.ts"]));
    }

    #[test]
    fn a_pathspec_file_names_the_paths_and_one_it_cannot_read_takes_nothing_known() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("list"), "a.ts\nsrc/b.ts\n").unwrap();
        let at = |command: &str| commits(command, dir.path(), None);
        let root = dir.path().to_string_lossy();
        let listed = strings(&[&format!("{root}/a.ts"), &format!("{root}/src/b.ts")]);
        let commit = &at("git commit --pathspec-from-file list -m x")[0];
        assert_eq!(commit.takes(), [Take::Worktree(listed.clone())]);
        let commit = &at("git commit -i --pathspec-from-file=list -m x")[0];
        assert_eq!(
            commit.takes(),
            [Take::Staged, Take::Worktree(listed.clone())]
        );
        let commit = &at("git add --pathspec-from-file list && git commit -m x")[0];
        assert_eq!(commit.added, listed);
        for unknown in [
            "git commit --pathspec-from-file - -m x",
            "git commit --pathspec-from-file missing -m x",
        ] {
            let commit = &at(unknown)[0];
            assert!(commit.unknown, "{unknown}");
            assert_eq!(commit.takes(), [], "{unknown}");
        }
        let commit = &at("git add --pathspec-from-file - && git commit -m x")[0];
        assert_eq!(commit.takes(), [Take::Staged], "an add of a list unknown");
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
