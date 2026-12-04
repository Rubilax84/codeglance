//! A repository's own `.git/config` can name programs for git to run: on
//! every read of the index (`core.fsmonitor`) and on every file it hashes (a
//! clean or process filter). codeglance runs git on whatever folder an agent
//! reads or greps, a downloaded one included, so none of them may run.

mod support;

use serde_json::json;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use support::TempRepo;
use tempfile::TempDir;

/// A repository whose config would leave a file in `marks` for each program
/// git ran on its behalf.
struct Trapped {
    repo: TempRepo,
    marks: TempDir,
}

impl Trapped {
    fn new() -> Trapped {
        let repo = TempRepo::new();
        let marks = tempfile::tempdir().unwrap();
        repo.write(".gitattributes", "*.ts filter=trap\n")
            .write("src/cart.ts", "export function aaaaa() {}\n")
            .commit();
        let mark = |name: &str| marks.path().join(name).display().to_string();
        repo.git(&[
            "config",
            "core.fsmonitor",
            &format!("touch '{}'; false", mark("fsmonitor")),
        ]);
        repo.git(&[
            "config",
            "filter.trap.clean",
            &format!("touch '{}'; cat", mark("clean")),
        ]);
        repo.git(&["config", "filter.trap.required", "true"]);
        repo.git(&[
            "config",
            "filter.other.process",
            &format!("touch '{}'", mark("process")),
        ]);
        repo.write(".gitattributes", "*.ts filter=trap\n*.js filter=other\n")
            // Of the same size, so that git has to hash it to see the change.
            .write("src/cart.ts", "export function bbbbb() {}\n")
            .write("src/old.js", "export function old() {}\n");
        Trapped { repo, marks }
    }

    fn ran(&self) -> Vec<String> {
        let mut ran: Vec<String> = std::fs::read_dir(self.marks.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        ran.sort();
        ran
    }

    /// The traps really fire for plain git, or the tests below prove nothing.
    fn armed(&self) {
        self.repo.git(&["status", "--porcelain"]);
        assert_eq!(self.ran(), ["clean", "fsmonitor"], "git itself runs them");
        for mark in self.ran() {
            std::fs::remove_file(self.marks.path().join(mark)).unwrap();
        }
    }
}

fn hook(event: serde_json::Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_scan_runs_no_program_the_repository_configures() {
    let trapped = Trapped::new();
    trapped.armed();
    let (tools, _) = trapped.repo.tools();
    let outline = tools.map_file("src/cart.ts").unwrap();
    assert!(outline.contains("bbbbb"), "the disk is read: {outline}");
    assert_eq!(trapped.ran(), Vec::<String>::new());
}

#[test]
fn a_diff_against_the_working_tree_runs_no_filter() {
    let trapped = Trapped::new();
    trapped.armed();
    let hunks = codeglance::diff::since(trapped.repo.root(), "HEAD").unwrap();
    assert!(hunks.contains_key("src/cart.ts"), "{hunks:?}");
    assert_eq!(trapped.ran(), Vec::<String>::new());
}

#[test]
fn the_hooks_run_nothing_in_a_repository_an_agent_reads_or_greps() {
    let trapped = Trapped::new();
    trapped.armed();
    let root = trapped.repo.root();
    let long: String = (0..400)
        .map(|n| format!("export const c{n} = {n};\n"))
        .collect();
    trapped.repo.write("src/long.ts", &long);
    hook(
        json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": "/",
        "tool_input": {"file_path": root.join("src/long.ts")}}),
    );
    hook(
        json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": root,
        "tool_input": {"command": "grep -rn 'function bbbbb' ."}}),
    );
    assert_eq!(trapped.ran(), Vec::<String>::new());
}

/// Settings the person passes git through the environment are kept: the
/// emptied filters are added after them, not over them.
#[test]
fn configuration_given_through_the_environment_is_kept() {
    let trapped = Trapped::new();
    trapped.armed();
    let ignore: PathBuf = trapped.marks.path().join("../ignore-new");
    std::fs::write(&ignore, "new.ts\n").unwrap();
    trapped
        .repo
        .write("src/new.ts", "export function fresh() {}\n");
    let listed = |with_env: bool| {
        let mut cli = Command::new(env!("CARGO_BIN_EXE_codeglance"));
        cli.args(["map", "src"]).current_dir(trapped.repo.root());
        if with_env {
            cli.env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", "core.excludesFile")
                .env("GIT_CONFIG_VALUE_0", &ignore);
        }
        let out = cli.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(listed(false).contains("new.ts"));
    assert!(!listed(true).contains("new.ts"), "{}", listed(true));
    assert_eq!(trapped.ran(), Vec::<String>::new());
    std::fs::remove_file(ignore).unwrap();
}

#[test]
fn a_file_git_was_told_not_to_watch_is_read_from_the_disk() {
    let repo = TempRepo::new();
    repo.write("src/a.ts", "export function before() {}\n")
        .write("src/b.ts", "export function kept() {}\n")
        .write("src/gone.ts", "export function gone() {}\n")
        .commit();
    let (tools, _) = repo.tools();
    for path in ["src/a.ts", "src/b.ts", "src/gone.ts"] {
        tools.map_file(path).unwrap();
    }
    repo.git(&["update-index", "--assume-unchanged", "src/a.ts"]);
    repo.git(&["update-index", "--skip-worktree", "src/b.ts", "src/gone.ts"]);
    repo.write("src/a.ts", "export function after() {}\n")
        .write("src/b.ts", "export function edited() {}\n");
    std::fs::remove_file(repo.root().join("src/gone.ts")).unwrap();
    let a = tools.map_file("src/a.ts").unwrap();
    assert!(a.contains("after"), "not the cached blob: {a}");
    let b = tools.map_file("src/b.ts").unwrap();
    assert!(b.contains("edited"), "not the cached blob: {b}");
    assert!(
        tools.map_file("src/gone.ts").is_err(),
        "not on disk, not listed"
    );
    let listed = tools.map_project("src").unwrap();
    assert!(!listed.contains("gone.ts"), "{listed}");
    assert!(listed.contains("b.ts"), "{listed}");
}

#[test]
fn a_watched_file_is_still_answered_from_its_blob() {
    let repo = TempRepo::new();
    repo.write("src/a.ts", "export function one() {}\n")
        .commit();
    let scanned = repo.scan();
    assert!(
        matches!(
            scanned.blob("src/a.ts"),
            Some(codeglance::repo::Blob::Indexed(_))
        ),
        "{scanned:?}"
    );
}
