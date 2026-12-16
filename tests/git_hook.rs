//! `codeglance hook pre-commit`, git's own hook: a commit that stages
//! changes in what another agent claimed on the board of the repository,
//! or of any worktree of it, is refused, naming who, why and until when;
//! the committer's own claims, ended ones and a board that cannot be read
//! let it go.

mod support;

use codeglance::board::{BOARDS_DIR, Board, Entry};
use codeglance::git_hook::{Committer, PreCommit, Verdict};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::{TempRepo, git_in};

const MIN: u64 = 60_000_000;
const NOW: u64 = 1_000_000 * MIN;

/// A repository with `src/a.ts` (two functions) and `src/b.ts` committed,
/// and an edit of `first` in `src/a.ts` staged.
fn staged() -> TempRepo {
    let repo = TempRepo::new();
    repo.write(
        "src/a.ts",
        "export function first() {\n  return 1;\n}\n\nexport function second() {\n  return 2;\n}\n",
    )
    .write("src/b.ts", "export const b = 1;\n")
    .commit();
    repo.write(
        "src/a.ts",
        "export function first() {\n  return 10;\n}\n\nexport function second() {\n  return 2;\n}\n",
    );
    repo.git(&["add", "src/a.ts"]);
    repo
}

/// Writes a claim on the board of `checkout` among `boards`.
fn claim(boards: &Path, checkout: &Path, by: &str, item: &str, until: u64, pid: Option<u32>) {
    let entry = Entry::claim(
        by,
        vec![item.into()],
        "moving the totals",
        NOW - MIN,
        until,
        pid,
    );
    Board::new(boards, checkout)
        .append(&entry.unwrap(), checkout)
        .unwrap();
}

fn gate(boards: &Path, committer: Committer) -> PreCommit {
    PreCommit::new(Some(boards.to_path_buf()), "git".into(), committer)
}

fn nobody() -> Committer {
    Committer::new(None, Vec::new())
}

fn refusal(verdict: Verdict) -> String {
    match verdict {
        Verdict::Refuse(why) => why,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn another_agent_s_claim_of_a_staged_file_refuses_the_commit_naming_who_why_and_until() {
    let repo = staged();
    let home = tempfile::tempdir().unwrap();
    let boards = home.path().join("boards");
    claim(
        &boards,
        repo.root(),
        "codex 7",
        "src/a.ts",
        NOW + 40 * MIN,
        None,
    );
    let why = refusal(gate(&boards, nobody()).verdict(repo.root(), NOW));
    assert!(
        why.contains("- codex 7 claimed src/a.ts: \"moving the totals\""),
        "{why}"
    );
    assert!(why.contains(" · until "), "{why}");
    assert!(why.contains(" UTC (40 min left)"), "{why}");
    assert!(!why.contains("worktree"), "its own checkout's board: {why}");
    assert!(!why.contains("--no-verify"), "never offered: {why}");
    for option in [
        "git restore --staged",
        "codeglance board",
        "wait for the claim to end",
        "If the claim is yours, set CODEGLANCE_AS",
    ] {
        assert!(why.contains(option), "{option}: {why}");
    }
    let inside = repo.root().join("src");
    assert!(matches!(
        gate(&boards, nobody()).verdict(&inside, NOW),
        Verdict::Refuse(_)
    ));
}

#[test]
fn a_claim_made_in_another_worktree_counts_in_this_one_and_the_other_way() {
    let repo = staged();
    repo.git(&["stash", "-q"]);
    repo.git(&["worktree", "add", "-q", ".worktrees/x", "-b", "x"]);
    repo.git(&["stash", "pop", "-q"]);
    repo.git(&["add", "src/a.ts"]);
    let x = repo.root().join(".worktrees/x");
    let home = tempfile::tempdir().unwrap();
    let boards = home.path().join("boards");
    claim(&boards, &x, "codex 7", "src/a.ts", NOW + 40 * MIN, None);
    let why = refusal(gate(&boards, nobody()).verdict(repo.root(), NOW));
    assert!(why.contains("· in the worktree "), "{why}");
    assert!(why.contains(".worktrees/x"), "{why}");
    // Now the main checkout's board holds a claim, and x stages the file.
    let boards = home.path().join("other-boards");
    claim(
        &boards,
        repo.root(),
        "claude 9",
        "src/b.ts",
        NOW + 40 * MIN,
        None,
    );
    std::fs::write(x.join("src/b.ts"), "export const b = 2;\n").unwrap();
    git_in(&x, &["add", "src/b.ts"]);
    let why = refusal(gate(&boards, nobody()).verdict(&x, NOW));
    assert!(why.contains("claude 9 claimed src/b.ts"), "{why}");
}

#[test]
fn the_committer_s_own_ended_released_and_unmet_claims_let_it_go() {
    let repo = staged();
    let home = tempfile::tempdir().unwrap();
    let boards = home.path().join("boards");
    assert_eq!(
        gate(&boards, nobody()).verdict(repo.root(), NOW),
        Verdict::Allow,
        "no board at all"
    );
    claim(&boards, repo.root(), "codex 7", "src/a.ts", NOW - 1, None);
    claim(&boards, repo.root(), "codex 8", "src/b.ts", NOW + MIN, None);
    claim(
        &boards,
        repo.root(),
        "codex 9",
        "src/a.ts#second",
        NOW + MIN,
        None,
    );
    assert_eq!(
        gate(&boards, nobody()).verdict(repo.root(), NOW),
        Verdict::Allow,
        "ended, another file, another symbol of the file"
    );
    claim(&boards, repo.root(), "cli", "src/a.ts", NOW + MIN, None);
    let named = Committer::new(Some("cli".into()), Vec::new());
    assert_eq!(
        gate(&boards, named).verdict(repo.root(), NOW),
        Verdict::Allow
    );
    let above = std::process::id();
    claim(
        &boards,
        repo.root(),
        "codex 4",
        "src/a.ts",
        NOW + MIN,
        Some(above),
    );
    let mine = Committer::new(Some("cli".into()), vec![above]);
    assert_eq!(
        gate(&boards, mine).verdict(repo.root(), NOW),
        Verdict::Allow
    );
    let not_mine = Committer::new(None, vec![above]);
    let why = refusal(gate(&boards, not_mine).verdict(repo.root(), NOW));
    assert!(
        why.contains("cli claimed src/a.ts") && !why.contains("codex 4"),
        "{why}"
    );
    let board = Board::new(&boards, repo.root());
    board
        .append(&Entry::release("cli", Vec::new(), NOW - 1), repo.root())
        .unwrap();
    assert_eq!(
        gate(&boards, Committer::new(None, vec![above])).verdict(repo.root(), NOW),
        Verdict::Allow,
        "released"
    );
}

#[test]
fn a_board_or_a_git_that_cannot_answer_lets_the_commit_go_with_a_warning() {
    let repo = staged();
    let home = tempfile::tempdir().unwrap();
    let boards = home.path().join("boards");
    let warned = |verdict: Verdict, said: &str| match verdict {
        Verdict::Warn(why) => assert!(why.contains(said), "{why}"),
        other => panic!("no warning: {other:?}"),
    };
    let board = Board::new(&boards, repo.root());
    std::fs::create_dir_all(board.dir().join("board.jsonl")).unwrap();
    warned(
        gate(&boards, nobody()).verdict(repo.root(), NOW),
        "could not be read",
    );
    std::fs::remove_dir(board.dir().join("board.jsonl")).unwrap();
    claim(&boards, repo.root(), "codex 7", "src/a.ts", NOW + MIN, None);
    let no_git = PreCommit::new(Some(boards.clone()), "/nonexistent/git".into(), nobody());
    warned(no_git.verdict(repo.root(), NOW), "git could not say");
    let homeless = PreCommit::new(None, "git".into(), nobody());
    warned(homeless.verdict(repo.root(), NOW), "no home directory");
    let outside = tempfile::tempdir().unwrap();
    warned(
        gate(&boards, nobody()).verdict(outside.path(), NOW),
        "not inside a git repository",
    );
}

/// `git commit` in `repo` with the installed hook, codeglance on the
/// path and `home` as the home directory.
fn commit(repo: &TempRepo, home: &Path, envs: &[(&str, &str)]) -> Output {
    commit_in(repo.root(), home, &[], envs)
}

/// `git commit` with `args` after its message in `dir`, with codeglance
/// on the path ahead of the rest, as `commit` does.
fn commit_in(dir: &Path, home: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_codeglance"));
    commit_with_path(dir, home, args, envs, bin.parent().unwrap())
}

/// `git commit` with `args` in `dir`, `first` ahead on the path.
fn commit_with_path(
    dir: &Path,
    home: &Path,
    args: &[&str],
    envs: &[(&str, &str)],
    first: &Path,
) -> Output {
    let path = format!(
        "{}:{}",
        first.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "commit", "-q", "-m", "x"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", home)
        .env("PATH", path)
        .env_remove("CODEGLANCE_AS")
        .env_remove("GIT_INDEX_FILE")
        .envs(envs.iter().copied())
        .output()
        .unwrap()
}

/// A repository with the hook installed, `src/a.ts` edited and not
/// staged, and another agent's claim of it on the board of `home`.
fn edited_and_claimed(home: &Path) -> TempRepo {
    let repo = staged();
    repo.git(&["restore", "--staged", "src/a.ts"]);
    assert!(install(&repo, false).status.success());
    claim(
        &home.join(BOARDS_DIR),
        repo.root(),
        "codex 7",
        "src/a.ts",
        codeglance::board::now() + 30 * MIN,
        None,
    );
    repo
}

fn assert_refused(out: &Output) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(stderr.contains("codex 7 claimed src/a.ts"), "{stderr}");
}

/// `commit -a` and `commit <path>` stage into a temporary index git hands
/// the hook through GIT_INDEX_FILE: the gate reads that one, and a plain
/// commit of the real index, which does not hold the edit, still goes.
#[test]
fn commit_all_and_commit_of_a_path_are_refused_on_a_claimed_file() {
    let home = tempfile::tempdir().unwrap();
    let repo = edited_and_claimed(home.path());
    assert_refused(&commit_in(repo.root(), home.path(), &["-a"], &[]));
    assert_refused(&commit_in(
        repo.root(),
        home.path(),
        &["--", "src/a.ts"],
        &[],
    ));
    assert_refused(&commit_in(
        repo.root(),
        home.path(),
        &["-o", "src/a.ts"],
        &[],
    ));
    let own = commit_in(
        repo.root(),
        home.path(),
        &["-a"],
        &[("CODEGLANCE_AS", "codex 7")],
    );
    assert!(
        own.status.success(),
        "{}",
        String::from_utf8_lossy(&own.stderr)
    );
    repo.write("src/a.ts", "export function first() {}\n");
    repo.write("src/b.ts", "export const b = 3;\n");
    repo.git(&["add", "src/b.ts"]);
    let other = commit(&repo, home.path(), &[]);
    assert!(
        other.status.success(),
        "the index stages only src/b.ts: {}",
        String::from_utf8_lossy(&other.stderr)
    );
}

#[test]
fn a_commit_all_in_a_worktree_is_refused_on_a_file_claimed_in_the_main_checkout() {
    let home = tempfile::tempdir().unwrap();
    let repo = edited_and_claimed(home.path());
    repo.git(&["stash", "-q"]);
    repo.git(&["worktree", "add", "-q", ".worktrees/x", "-b", "x"]);
    let x = repo.root().join(".worktrees/x");
    std::fs::write(x.join("src/a.ts"), "export function first() {}\n").unwrap();
    assert_refused(&commit_in(&x, home.path(), &["-a"], &[]));
    assert_refused(&commit_in(&x, home.path(), &["--", "src/a.ts"], &[]));
    std::fs::write(x.join("src/b.ts"), "export const b = 4;\n").unwrap();
    let unclaimed = commit_in(&x, home.path(), &["--", "src/b.ts"], &[]);
    assert!(
        unclaimed.status.success(),
        "{}",
        String::from_utf8_lossy(&unclaimed.stderr)
    );
}

/// A relative GIT_INDEX_FILE is the top level's, wherever the gate is
/// asked from; without one the real index is read, which stages nothing.
#[test]
fn the_index_git_hands_the_hook_is_read_relative_to_the_top_level() {
    let repo = staged();
    repo.git(&["restore", "--staged", "src/a.ts"]);
    let added = Command::new("git")
        .arg("-C")
        .arg(repo.root())
        .args(["add", "src/a.ts"])
        .env("GIT_INDEX_FILE", ".git/hook-index")
        .status()
        .unwrap();
    assert!(added.success());
    let home = tempfile::tempdir().unwrap();
    let boards = home.path().join("boards");
    claim(
        &boards,
        repo.root(),
        "codex 7",
        "src/a.ts",
        NOW + 40 * MIN,
        None,
    );
    let src = repo.root().join("src");
    let real = gate(&boards, nobody()).verdict(&src, NOW);
    assert_eq!(real, Verdict::Allow);
    let handed = gate(&boards, nobody())
        .with_index_file(Some(".git/hook-index".into()))
        .verdict(&src, NOW);
    assert!(refusal(handed).contains("codex 7 claimed src/a.ts"));
}

/// The script blocks on the refusal's own status and nothing else: an
/// older codeglance that does not know the hook (clap's status 2), or one
/// that cannot run, lets the commit go with a warning.
#[test]
fn a_codeglance_that_fails_rather_than_refuses_lets_the_commit_go() {
    let home = tempfile::tempdir().unwrap();
    let repo = edited_and_claimed(home.path());
    let stubs = tempfile::tempdir().unwrap();
    let stub = stubs.path().join("codeglance");
    std::fs::write(
        &stub,
        "#!/bin/sh\necho \"error: unexpected argument 'pre-commit' found\" >&2\nexit 2\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let old = commit_with_path(repo.root(), home.path(), &["-a"], &[], stubs.path());
    let stderr = String::from_utf8_lossy(&old.stderr).into_owned();
    assert!(old.status.success(), "{stderr}");
    assert!(
        stderr.contains("hook failed (status 2), the commit goes"),
        "{stderr}"
    );
}

/// The binary itself: a refusal exits with its own status, and a working
/// folder it cannot name lets the commit go.
#[test]
fn the_refusal_has_a_status_of_its_own_and_a_lost_folder_fails_open() {
    let home = tempfile::tempdir().unwrap();
    let repo = staged();
    claim(
        &home.path().join(BOARDS_DIR),
        repo.root(),
        "codex 7",
        "src/a.ts",
        codeglance::board::now() + 30 * MIN,
        None,
    );
    let refused = board_command(&repo, home.path(), &["hook", "pre-commit"], &[]);
    assert_eq!(
        refused.status.code(),
        Some(codeglance::git_hook::REFUSED_STATUS)
    );
    let gone = repo.root().join("gone");
    std::fs::create_dir(&gone).unwrap();
    let lost = Command::new("sh")
        .arg("-c")
        .arg("cd \"$1\" && rmdir \"$1\" && exec \"$2\" hook pre-commit")
        .args(["sh"])
        .arg(&gone)
        .arg(env!("CARGO_BIN_EXE_codeglance"))
        .env("HOME", home.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&lost.stderr);
    assert!(lost.status.success(), "{stderr}");
    assert!(stderr.contains("the commit goes: No such file"), "{stderr}");
}

/// An empty CODEGLANCE_AS is no name: the command line writes as `cli`.
#[test]
fn an_empty_name_in_the_environment_is_the_command_line_s_own() {
    let repo = staged();
    let home = tempfile::tempdir().unwrap();
    let blank = [("CODEGLANCE_AS", "")];
    for args in [
        &["claim", "src/a.ts"][..],
        &["note", "moving it"],
        &["board"],
        &["release"],
    ] {
        let out = board_command(&repo, home.path(), args, &blank);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let seen = board_command(&repo, home.path(), &["board", "--as", "lead"], &[]);
    let seen = String::from_utf8_lossy(&seen.stdout).into_owned();
    assert!(seen.contains("cli"), "{seen}");
}

fn install(repo: &TempRepo, force: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
    command
        .args(["hook", "install-git"])
        .current_dir(repo.root());
    if force {
        command.arg("--force");
    }
    command.output().unwrap()
}

#[test]
fn the_installed_hook_refuses_in_git_itself_and_takes_the_committer_s_name() {
    let repo = staged();
    let home = tempfile::tempdir().unwrap();
    let hooks = repo.root().join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\nexit 0\n").unwrap();
    let refused = install(&repo, false);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--force"));
    let forced = install(&repo, true);
    let said = String::from_utf8_lossy(&forced.stdout).into_owned();
    assert!(
        forced.status.success() && said.contains("kept as"),
        "{said}"
    );
    let boards = home.path().join(BOARDS_DIR);
    let now = codeglance::board::now();
    claim(
        &boards,
        repo.root(),
        "codex 7",
        "src/a.ts",
        now + 30 * MIN,
        None,
    );
    let stopped = commit(&repo, home.path(), &[]);
    let stderr = String::from_utf8_lossy(&stopped.stderr).into_owned();
    assert!(!stopped.status.success(), "{stderr}");
    assert!(stderr.contains("codex 7 claimed src/a.ts"), "{stderr}");
    let as_codex = commit(&repo, home.path(), &[("CODEGLANCE_AS", "codex 7")]);
    assert!(
        as_codex.status.success(),
        "{}",
        String::from_utf8_lossy(&as_codex.stderr)
    );
    repo.write("src/a.ts", "export function first() {}\n");
    repo.git(&["add", "src/a.ts"]);
    let without = commit(&repo, home.path(), &[("PATH", "/usr/bin:/bin")]);
    assert!(
        without.status.success(),
        "no codeglance on the path: it goes"
    );
}

/// `codeglance` on the command line in `repo` with `home` and `envs`.
fn board_command(repo: &TempRepo, home: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .current_dir(repo.root())
        .env("HOME", home)
        .env_remove("CODEGLANCE_AS")
        // Run by Codex, an entry would carry its session.
        .env_remove("CODEX_THREAD_ID")
        .envs(envs.iter().copied())
        .output()
        .unwrap()
}

/// The command line's claim, note and release take their name from
/// CODEGLANCE_AS as the hook does, so one agent is one name for both;
/// `--as` still wins.
#[test]
fn the_command_line_writes_under_the_name_the_hook_reads() {
    let repo = staged();
    let home = tempfile::tempdir().unwrap();
    assert!(install(&repo, false).status.success());
    let codex = [("CODEGLANCE_AS", "codex 7")];
    let claimed = board_command(&repo, home.path(), &["claim", "src/a.ts"], &codex);
    assert!(
        claimed.status.success(),
        "{}",
        String::from_utf8_lossy(&claimed.stderr)
    );
    let noted = board_command(&repo, home.path(), &["note", "moving it"], &codex);
    assert!(noted.status.success());
    let board = board_command(&repo, home.path(), &["board", "--as", "lead"], &[]);
    let seen = String::from_utf8_lossy(&board.stdout).into_owned();
    assert!(seen.contains("codex 7") && !seen.contains("cli"), "{seen}");
    let stopped = commit(&repo, home.path(), &[]);
    let stderr = String::from_utf8_lossy(&stopped.stderr).into_owned();
    assert!(!stopped.status.success(), "{stderr}");
    assert!(stderr.contains("codex 7 claimed src/a.ts"), "{stderr}");
    let own = commit(&repo, home.path(), &codex);
    assert!(
        own.status.success(),
        "{}",
        String::from_utf8_lossy(&own.stderr)
    );

    repo.write("src/a.ts", "export function again() {}\n");
    repo.git(&["add", "src/a.ts"]);
    let flag = board_command(
        &repo,
        home.path(),
        &["claim", "src/a.ts", "--as", "aider"],
        &codex,
    );
    assert!(flag.status.success());
    let as_codex = commit(&repo, home.path(), &codex);
    assert!(
        !as_codex.status.success(),
        "--as wins over CODEGLANCE_AS: aider holds it"
    );
    let released = board_command(&repo, home.path(), &["release", "--as", "aider"], &codex);
    assert!(released.status.success());
    let mine = board_command(&repo, home.path(), &["release"], &codex);
    assert!(mine.status.success());
    let anyone = commit(&repo, home.path(), &[]);
    assert!(
        anyone.status.success(),
        "codex 7 released under its name: {}",
        String::from_utf8_lossy(&anyone.stderr)
    );
}

#[test]
fn a_claim_by_a_server_the_committing_agent_started_is_its_own() {
    let repo = staged();
    let home = tempfile::tempdir().unwrap();
    assert!(install(&repo, false).status.success());
    let boards = home.path().join(BOARDS_DIR);
    let now = codeglance::board::now();
    // A server this test started, its mark naming the test as its agent:
    // git, then the hook, run below the test.
    let mut server = Command::new("sleep").arg("30").spawn().unwrap();
    let pid = server.id();
    claim(
        &boards,
        repo.root(),
        "codex 1",
        "src/a.ts",
        now + 30 * MIN,
        Some(pid),
    );
    let stopped = commit(&repo, home.path(), &[]);
    assert!(!stopped.status.success(), "no mark yet: another agent's");
    let present = Board::new(&boards, repo.root()).dir().join("present");
    std::fs::create_dir_all(&present).unwrap();
    let mark = format!(
        r#"{{"by":"codex 1","pid":{pid},"since":0,"parent":{}}}"#,
        std::process::id()
    );
    std::fs::write(present.join(pid.to_string()), mark).unwrap();
    let went = commit(&repo, home.path(), &[]);
    let _ = server.kill();
    let _ = server.wait();
    assert!(
        went.status.success(),
        "{}",
        String::from_utf8_lossy(&went.stderr)
    );
}
