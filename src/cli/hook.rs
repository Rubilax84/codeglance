//! `codeglance hook`: one event on stdin, the answer on stdout; and with
//! a subcommand, git's own hooks.

use super::args::GitHook;
use anyhow::Result;
use codeglance::board::{self, Board};
use codeglance::git_hook::{Committer, PreCommit, Verdict, install};
use codeglance::hook;
use codeglance::repo::Repo;

/// The status git takes for a refused commit.
const REFUSED: i32 = 1;

/// `codeglance hook pre-commit` and `install-git`.
pub fn git(hook: &GitHook) -> Result<()> {
    let cwd = std::env::current_dir()?;
    match hook {
        GitHook::PreCommit => {
            let gate = PreCommit::new(Board::boards_dir(), "git".into(), Committer::current());
            match gate.verdict(&cwd, board::now()) {
                Verdict::Allow => {}
                Verdict::Warn(why) => eprintln!("{why}"),
                Verdict::Refuse(why) => {
                    eprintln!("{why}");
                    std::process::exit(REFUSED);
                }
            }
        }
        GitHook::InstallGit { force } => {
            println!("{}", install(&Repo::toplevel(&cwd)?, *force)?);
        }
    }
    Ok(())
}

/// Always exits 0: a hook that fails must leave Claude Code alone, never
/// block an agent's work, so unreadable input is simply no answer.
pub fn run() {
    let mut input = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
    let Ok(event) = serde_json::from_str(&input) else {
        return;
    };
    if let Some(answer) = hook::answer(&event) {
        println!("{answer}");
    }
}
