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
use support::hook_run::hook_at_home;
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
            .write("notes.md", "one\n")
            .write("log.txt", "one\n")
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
        repo.git(&[
            "config",
            "diff.conv.textconv",
            &format!("touch '{}'; cat", mark("textconv")),
        ]);
        repo.git(&[
            "config",
            "diff.ext.command",
            &format!("touch '{}'; true", mark("external")),
        ]);
        repo.write(
            ".gitattributes",
            "*.ts filter=trap\n*.js filter=other\n*.md diff=ext\n*.txt diff=conv\n",
        )
        .write("notes.md", "two\n")
        .write("log.txt", "two\n")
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
        self.repo.git(&["diff", "--", "notes.md", "log.txt"]);
        assert_eq!(self.ran(), ["clean", "external", "fsmonitor", "textconv"]);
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

#[test]
fn the_diff_guard_measures_without_running_what_the_repository_configures() {
    let trapped = Trapped::new();
    trapped.armed();
    let home = tempfile::tempdir().unwrap();
    for command in [
        "git diff",
        "git diff HEAD",
        "git diff -U3 HEAD",
        "git show HEAD",
    ] {
        let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
            "cwd": trapped.repo.root(), "transcript_path": "/p/session-1.jsonl",
            "tool_input": {"command": command}});
        assert_eq!(
            hook_at_home(&event, home.path()),
            "",
            "{command}: small, silent"
        );
        assert_eq!(trapped.ran(), Vec::<String>::new(), "{command}");
    }
}

/// A diff in a repository with a submodule looks into the submodule's
/// working tree with git started there, under the submodule's own config.
#[test]
fn a_diff_beside_a_submodule_runs_nothing_its_config_names() {
    let sub = TempRepo::new();
    sub.write("s.ts", "export const a = 1;\n").commit();
    let repo = TempRepo::new();
    repo.write("a.txt", "a\n").commit();
    let from = sub.root().display().to_string();
    repo.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &from,
        "sub",
    ]);
    repo.git(&["commit", "-q", "-m", "sub"]);
    let marks = tempfile::tempdir().unwrap();
    let mark = marks.path().join("clean");
    let inside = |args: &[&str]| support::git_in(&repo.root().join("sub"), args);
    inside(&[
        "config",
        "filter.subtrap.clean",
        &format!("touch '{}'; cat", mark.display()),
    ]);
    std::fs::write(
        repo.root().join("sub/.gitattributes"),
        "*.ts filter=subtrap\n",
    )
    .unwrap();
    std::fs::write(repo.root().join("sub/s.ts"), "export const b = 1;\n").unwrap();
    repo.write("a.txt", "b\n");
    repo.git(&["diff", "--shortstat"]);
    assert!(mark.exists(), "git itself runs it");
    std::fs::remove_file(&mark).unwrap();
    let home = tempfile::tempdir().unwrap();
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
        "cwd": repo.root(), "transcript_path": "/p/session-1.jsonl",
        "tool_input": {"command": "git diff"}});
    assert_eq!(hook_at_home(&event, home.path()), "");
    assert!(!mark.exists());
}

/// A commit's signature is checked by the program the repository names
/// when its config asks `git show` to show signatures.
#[test]
fn showing_a_signed_commit_runs_no_signature_program() {
    let repo = TempRepo::new();
    let tools = tempfile::tempdir().unwrap();
    let mark = tools.path().join("verified");
    let gpg = tools.path().join("gpg");
    std::fs::write(
        &gpg,
        format!(
            "#!/bin/sh\ncase \"$*\" in *--verify*) touch '{}'; exit 1;; esac\ncat >/dev/null\n\
             printf '\\n[GNUPG:] SIG_CREATED \\n' >&2\n\
             printf -- '-----BEGIN PGP SIGNATURE-----\\nAA\\n-----END PGP SIGNATURE-----\\n'\n",
            mark.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&gpg, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    repo.write("a.txt", "a\n").commit();
    repo.git(&["config", "gpg.program", &gpg.display().to_string()]);
    repo.git(&["commit", "-q", "-S", "--allow-empty", "-m", "signed"]);
    repo.git(&["config", "log.showSignature", "true"]);
    repo.git(&["show", "HEAD"]);
    assert!(mark.exists(), "git itself runs it");
    std::fs::remove_file(&mark).unwrap();
    let home = tempfile::tempdir().unwrap();
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
        "cwd": repo.root(), "transcript_path": "/p/session-1.jsonl",
        "tool_input": {"command": "git show HEAD"}});
    assert_eq!(hook_at_home(&event, home.path()), "");
    assert!(!mark.exists());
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
