use super::*;
use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::{Duration, Instant};

mod pull_request;

/// What a stand-in `gh` is given: a script just written takes a while to
/// start the first time, so seconds.
const STAND_IN_TIMEOUT: Duration = Duration::from_secs(10);

/// A repository of two commits, `a.txt` and the lockfile changed `lines`
/// lines in the second, and a sessions folder, for one session.
struct Session {
    repo: tempfile::TempDir,
    sessions: tempfile::TempDir,
    tools: tempfile::TempDir,
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap()
        .status;
    assert!(status.success(), "git {args:?}");
}

impl Session {
    fn new(lines: usize) -> Session {
        let session = Session {
            repo: tempfile::tempdir().unwrap(),
            sessions: tempfile::tempdir().unwrap(),
            tools: tempfile::tempdir().unwrap(),
        };
        let dir = session.repo.path();
        git(dir, &["init", "-q"]);
        fs::write(dir.join("a.txt"), "old\n").unwrap();
        fs::write(dir.join("Cargo.lock"), "old\n").unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", "one"]);
        fs::write(dir.join("a.txt"), "new\n".repeat(lines)).unwrap();
        fs::write(dir.join("Cargo.lock"), "new\n".repeat(lines)).unwrap();
        git(dir, &["commit", "-q", "-am", "two | pipes"]);
        session
    }

    /// A guard whose `gh` is the script `body`, waiting 300 ms for it.
    /// A guard whose `gh` runs `body`, given seconds: a script just
    /// written takes a while to start the first time.
    fn guard(&self, body: &str) -> DiffGuard {
        self.guard_within(body, STAND_IN_TIMEOUT)
    }

    fn guard_within(&self, body: &str, timeout: Duration) -> DiffGuard {
        let gh = self.tools.path().join("gh");
        fs::write(&gh, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
        DiffGuard::new(
            self.sessions.path().to_path_buf(),
            Measurer::with_gh(gh.into(), timeout),
        )
    }

    fn event(&self, tool: &str, command: &str, cwd: &Path) -> Value {
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": tool,
            "tool_input": {"command": command},
            "cwd": cwd,
            "transcript_path": "/home/me/.claude/projects/-r/5e551on.jsonl",
        })
    }

    fn run(&self, command: &str) -> Option<String> {
        self.guard("exit 1")
            .refusal(&self.event("Bash", command, self.repo.path()))
    }
}

#[test]
fn a_small_diff_runs() {
    let session = Session::new(10);
    assert_eq!(session.run("git diff HEAD~1"), None);
    assert_eq!(session.run("git show HEAD"), None);
}

#[test]
fn the_limit_is_in_changed_lines_insertions_and_deletions() {
    // 2 files of `n` insertions and one deletion each: 2n + 2.
    let at = Session::new(LARGE_DIFF_LINES / 2 - 1);
    assert_eq!(at.run("git diff HEAD~1"), None);
    let over = Session::new(LARGE_DIFF_LINES / 2);
    assert!(over.run("git diff HEAD~1").is_some());
}

#[test]
fn a_large_diff_is_refused_with_its_stat_and_the_ways_in() {
    let session = Session::new(500);
    let text = session.run("git diff HEAD~1").unwrap();
    assert!(text.contains("a.txt |"), "{text}");
    assert!(text.contains("2 files changed"), "{text}");
    assert!(
        text.contains("Not worth reading, skip them: Cargo.lock."),
        "{text}"
    );
    assert!(text.contains("`git diff HEAD~1 -- <path>`"), "{text}");
    assert!(text.contains("codeglance review --diff <base>"), "{text}");
    assert!(text.contains("same call again"), "{text}");
    for printed in [
        "git diff -U3 HEAD~1",
        "git diff --unified=1 -p --color HEAD~1",
    ] {
        let again = session.run(printed).unwrap();
        assert!(
            again.contains("(2 files changed, 1000 insertions(+), 2 deletions(-))"),
            "{again}"
        );
        assert!(
            !again.contains("@@"),
            "{printed}: no patch line in it: {again}"
        );
    }
    let shown = session.run("git show HEAD").unwrap();
    assert!(shown.contains("`git show HEAD -- <path>`"), "{shown}");
    assert!(
        !shown.contains("pipes"),
        "no commit message among the files: {shown}"
    );
}

#[test]
fn the_files_listed_are_capped_and_the_rest_counted() {
    let session = Session::new(1);
    let dir = session.repo.path();
    for number in 0..70 {
        fs::write(dir.join(format!("f{number}.txt")), "x\n".repeat(10)).unwrap();
    }
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "many"]);
    let text = session.run("git diff HEAD~1").unwrap();
    assert!(text.contains("... and 10 more files"), "{text}");
    assert_eq!(text.lines().filter(|line| line.contains(" | ")).count(), 60);
    assert!(!text.contains("Not worth reading"), "{text}");
}

#[test]
fn a_diff_that_is_not_the_whole_output_runs() {
    let session = Session::new(500);
    for command in [
        "git diff HEAD~1 | head",
        "git diff HEAD~1 | grep new | wc -l",
        "git diff HEAD~1 > /dev/null",
        "git diff HEAD~1 && echo done",
        "echo a; git diff HEAD~1",
        "git diff HEAD~1 --stat",
        "git diff HEAD~1 --name-only",
        "git diff HEAD~1 --numstat",
        "git diff HEAD~1 --shortstat",
        "git diff HEAD~1 -- a.txt",
        "git diff HEAD~1 a.txt",
        "git diff HEAD~1 --ext-diff",
        "git diff HEAD~1 --stat=100",
        "git diff HEAD~1 --name-status",
        "git status",
    ] {
        assert_eq!(session.run(command), None, "{command}");
    }
}

#[test]
fn the_cd_in_front_of_the_diff_is_where_it_is_measured() {
    let session = Session::new(500);
    let elsewhere = tempfile::tempdir().unwrap();
    let guard = session.guard("exit 1");
    let call = |command: String| guard.refusal(&session.event("Bash", &command, elsewhere.path()));
    assert_eq!(call("git diff HEAD~1".into()), None);
    let cd = format!("cd {} && git diff HEAD~1", session.repo.path().display());
    assert!(call(cd).is_some());
    assert_eq!(call("cd - && git diff HEAD~1".into()), None);
}

#[test]
fn a_diff_git_cannot_measure_runs() {
    let session = Session::new(500);
    assert_eq!(session.run("git diff nosuchrevision"), None);
    assert_eq!(session.run("git diff HEAD~9"), None);
}

#[test]
fn an_option_that_could_run_a_program_is_never_run() {
    let session = Session::new(500);
    let marker = session.repo.path().join("ran");
    for option in [
        format!("--output={}", marker.display()),
        format!("--ext-diff --output {}", marker.display()),
        format!("-c core.pager=touch\\ {}", marker.display()),
        format!("--exec=touch\\ {}", marker.display()),
    ] {
        assert_eq!(
            session.run(&format!("git diff HEAD~1 {option}")),
            None,
            "{option}"
        );
        assert_eq!(
            session.run(&format!("git -c x=y diff HEAD~1 {option}")),
            None
        );
    }
    assert_eq!(session.run("git diff --upload-pack=x HEAD~1"), None);
    assert!(!marker.exists());
}

#[test]
fn the_call_refused_runs_when_made_again_once() {
    let session = Session::new(500);
    let guard = session.guard("exit 1");
    let event = session.event("Bash", "git diff HEAD~1", session.repo.path());
    let other = session.event("Bash", "git show HEAD", session.repo.path());
    assert!(guard.refusal(&event).is_some());
    assert_eq!(guard.refusal(&event), None);
    assert!(guard.refusal(&event).is_some(), "the way past is used up");
    assert!(guard.refusal(&other).is_some());
    assert_eq!(
        guard.refusal(&event),
        None,
        "another call refused since takes nothing of its way past"
    );
    assert_eq!(guard.refusal(&other), None);
}

#[test]
fn the_hatch_of_the_diff_guard_is_not_the_one_of_the_reread_guard() {
    let session = Session::new(500);
    let guard = session.guard("exit 1");
    let event = session.event("Bash", "git diff HEAD~1", session.repo.path());
    assert!(guard.refusal(&event).is_some());
    let memory = Memory::of(session.sessions.path(), &event).unwrap();
    assert_eq!(memory.names_oldest_first("diff-refused-").len(), 1);
    assert_eq!(
        memory.names_oldest_first("reread-refused-"),
        Vec::<String>::new(),
        "the files are named after the guard and the call's hash"
    );
}

#[test]
fn another_tool_is_not_judged_and_without_a_place_to_keep_the_hatch_nothing_is_refused() {
    let session = Session::new(500);
    let guard = session.guard("exit 1");
    assert_eq!(
        guard.refusal(&session.event("Read", "git diff HEAD~1", session.repo.path())),
        None
    );
    let homeless = DiffGuard::new("relative".into(), Measurer::standard());
    let event = session.event("Bash", "git diff HEAD~1", session.repo.path());
    assert_eq!(homeless.refusal(&event), None);
    let mut no_command = event.clone();
    no_command["tool_input"] = json!({});
    assert_eq!(guard.refusal(&no_command), None);
}

/// The files are listed for `git diff -- <path>`, which the agent runs from
/// its cwd: below the root each is named from there, whatever
/// `diff.relative` says, and the files outside the cwd are listed too.
#[test]
fn below_the_root_the_files_are_named_from_the_cwd() {
    let session = Session::new(500);
    let dir = session.repo.path();
    let sub = dir.join("sub");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("b.txt"), "old\n").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "three"]);
    fs::write(sub.join("b.txt"), "new\n".repeat(500)).unwrap();
    git(dir, &["commit", "-q", "-am", "four"]);
    git(dir, &["config", "diff.relative", "true"]);
    let guard = session.guard("exit 1");
    let text = guard
        .refusal(&session.event("Bash", "git diff HEAD~3", &sub))
        .unwrap();
    assert!(text.contains("\nb.txt | 500"), "{text}");
    assert!(text.contains("\n../a.txt | 501"), "{text}");
    assert!(text.contains("\n../Cargo.lock | 501"), "{text}");
    let from_root = session.guard("exit 1");
    let text = from_root
        .refusal(&session.event("Bash", "cd sub && git diff HEAD~3", dir))
        .unwrap();
    assert!(text.contains("\nsub/b.txt | 500"), "{text}");
    assert!(text.contains("\na.txt | 501"), "{text}");
}

/// A pull request's files, from the top level on GitHub, are named from a
/// cwd below the root as well.
#[test]
fn below_the_root_a_pull_request_s_files_are_named_from_the_cwd() {
    let session = Session::new(1);
    let sub = session.repo.path().join("src");
    fs::create_dir(&sub).unwrap();
    let answer = r#"{"additions":300,"deletions":200,"files":[
      {"path":"src/small.rs","additions":300,"deletions":200}]}"#;
    let guard = session.guard(&format!("cat <<'EOF'\n{answer}\nEOF"));
    let text = guard
        .refusal(&session.event("Bash", "gh pr diff 42", &sub))
        .unwrap();
    assert!(text.contains("\nsmall.rs | 500 +300 -200"), "{text}");
}

/// Outside any repository there is no top level to name a file from: it
/// is listed as GitHub gave it.
#[test]
fn outside_a_repository_a_pull_request_s_files_are_listed_as_given() {
    let session = Session::new(1);
    let outside = tempfile::tempdir().unwrap();
    let answer = r#"{"additions":300,"deletions":200,"files":[
      {"path":"src/small.rs","additions":300,"deletions":200}]}"#;
    let guard = session.guard(&format!("cat <<'EOF'\n{answer}\nEOF"));
    let text = guard
        .refusal(&session.event("Bash", "gh pr diff 42", outside.path()))
        .unwrap();
    assert!(text.contains("\nsrc/small.rs | 500 +300 -200"), "{text}");
}
