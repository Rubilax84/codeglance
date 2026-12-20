//! `codeglance hook`: one event on stdin, the answer on stdout; and with
//! a subcommand, git's own hooks.

use super::args::GitHook;
use anyhow::Result;
use codeglance::board::{self, Board};
use codeglance::git_hook::{
    Committer, INDEX_FILE_ENV, PreCommit, REFUSED_STATUS, Verdict, install,
};
use codeglance::hook;
use codeglance::repo::Repo;
use std::path::PathBuf;

/// `codeglance hook pre-commit` and `install-git`.
pub fn git(hook: &GitHook) -> Result<()> {
    match hook {
        GitHook::PreCommit => pre_commit(),
        GitHook::InstallGit { force } => {
            let cwd = std::env::current_dir()?;
            println!("{}", install(&Repo::toplevel(&cwd)?, *force)?);
        }
    }
    Ok(())
}

/// Exits with `REFUSED_STATUS` only on a refusal, the one status the
/// installed script blocks a commit on; whatever else goes wrong lets the
/// commit go with a warning.
fn pre_commit() {
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => {
            eprintln!("codeglance: the board was not checked, the commit goes: {error}");
            return;
        }
    };
    let index_file = std::env::var_os(INDEX_FILE_ENV).map(PathBuf::from);
    let gate = PreCommit::new(Board::boards_dir(), "git".into(), Committer::current())
        .with_index_file(index_file);
    match gate.verdict(&cwd, board::now()) {
        Verdict::Allow => {}
        Verdict::Warn(why) => eprintln!("{why}"),
        Verdict::Refuse(why) => {
            eprintln!("{why}");
            std::process::exit(REFUSED_STATUS);
        }
    }
}

/// Always exits 0: a hook that fails must leave Claude Code alone, never
/// block an agent's work, so unreadable input is simply no answer.
pub fn run() {
    let mut input = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
    let Ok(event) = serde_json::from_str(&input) else {
        return;
    };
    let started = std::time::Instant::now();
    if let Some(answer) = hook::answer_with_context(&event, || {
        hook::prompt_context::notice(&event, started, &std::env::current_exe().ok()?)
    }) {
        println!("{answer}");
    }
}
