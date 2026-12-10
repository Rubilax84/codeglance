//! A guard answers only about a repository within the reach of the event's
//! `cwd`: the repository that holds it, or the folder of repositories it
//! is. A hook answers before the harness asks the user anything, so an
//! answer about another repository would hand over its source unasked.

mod support;

use codeglance::hook::LONG_FILE_LINES;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use support::git_in;
use support::hook_run::{hook_at_home, refused, source};

const SECRETS: &str = "export function loadSecrets() {\n  return 'k';\n}\n";

/// A folder holding the repositories `r1` and `r2`, each with
/// `src/secrets.ts` and a long `src/long.ts`, and a home for the hook.
struct Machine {
    folder: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Machine {
    fn new() -> Machine {
        let machine = Machine {
            folder: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        };
        for name in ["r1", "r2"] {
            let dir = machine.dir().join(name);
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::write(dir.join("src/secrets.ts"), SECRETS).unwrap();
            std::fs::write(dir.join("src/long.ts"), source(LONG_FILE_LINES + 1)).unwrap();
            git_in(&dir, &["init", "-q", "-b", "main"]);
            git_in(&dir, &["add", "-A"]);
            git_in(&dir, &["commit", "-q", "--no-verify", "-m", "f"]);
        }
        machine
    }

    fn dir(&self) -> PathBuf {
        self.folder.path().canonicalize().unwrap()
    }

    fn repo(&self, name: &str) -> PathBuf {
        self.dir().join(name)
    }

    fn answer(&self, event: Value) -> Option<String> {
        refused(&hook_at_home(&event, self.home.path()))
    }

    fn bash(&self, cwd: Option<&Path>, command: &str) -> Option<String> {
        let mut event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
            "tool_input": {"command": command}});
        if let Some(cwd) = cwd {
            event["cwd"] = json!(cwd);
        }
        self.answer(event)
    }

    fn read(&self, cwd: Option<&Path>, file: &Path) -> Option<String> {
        let mut event = json!({"hook_event_name": "PreToolUse", "tool_name": "Read",
            "tool_input": {"file_path": file}});
        if let Some(cwd) = cwd {
            event["cwd"] = json!(cwd);
        }
        self.answer(event)
    }

    /// The answer to a grep alone for where `loadSecrets` is defined.
    fn grep_place(&self, cwd: Option<&Path>, src: &Path) -> Option<String> {
        let command = format!("grep -rn 'function loadSecrets' {}", src.display());
        self.bash(cwd, &command)
    }
}

#[test]
fn a_grep_of_another_repository_runs() {
    let machine = Machine::new();
    let (r1, r2) = (machine.repo("r1"), machine.repo("r2"));
    assert_eq!(machine.grep_place(Some(&r1), &r2.join("src")), None);
    let cd = format!("cd {} && grep -rn 'function loadSecrets' src", r2.display());
    assert_eq!(machine.bash(Some(&r1), &cd), None);
}

#[test]
fn a_grep_of_the_session_s_repository_is_answered() {
    let machine = Machine::new();
    let r1 = machine.repo("r1");
    let answer = machine.grep_place(Some(&r1), &r1.join("src")).unwrap();
    assert!(answer.contains("src/secrets.ts:"), "{answer}");
}

#[test]
fn a_grep_from_a_folder_of_repositories_into_one_of_them_is_answered() {
    let machine = Machine::new();
    let answer = machine
        .grep_place(Some(&machine.dir()), &machine.repo("r2").join("src"))
        .unwrap();
    let r2 = machine.repo("r2");
    let place = format!("paths from {}:\nsrc/secrets.ts:1", r2.display());
    assert!(answer.contains(&place), "{answer}");
}

#[test]
fn a_grep_through_a_link_that_leads_out_runs() {
    let machine = Machine::new();
    let r1 = machine.repo("r1");
    std::os::unix::fs::symlink(machine.repo("r2"), r1.join("link")).unwrap();
    assert_eq!(machine.grep_place(Some(&r1), &r1.join("link/src")), None);
}

#[test]
fn a_grep_without_an_absolute_cwd_runs() {
    let machine = Machine::new();
    let src = machine.repo("r1").join("src");
    assert_eq!(machine.grep_place(None, &src), None);
    assert_eq!(machine.grep_place(Some(Path::new("r1")), &src), None);
}

#[test]
fn a_read_of_another_repository_runs() {
    let machine = Machine::new();
    let long = machine.repo("r2").join("src/long.ts");
    assert_eq!(machine.read(Some(&machine.repo("r1")), &long), None);
    let cat = format!("cat {}", long.display());
    assert_eq!(machine.bash(Some(&machine.repo("r1")), &cat), None);
}

/// A call that reads a file here and one beyond the reach says nothing of
/// either: an outline of the one here would still name the call refused.
#[test]
fn a_read_of_files_here_and_in_another_repository_runs() {
    let machine = Machine::new();
    let cat = format!(
        "cat {} {}",
        machine.repo("r1").join("src/long.ts").display(),
        machine.repo("r2").join("src/long.ts").display()
    );
    assert_eq!(machine.bash(Some(&machine.repo("r1")), &cat), None);
}

#[test]
fn a_read_of_the_session_s_repository_is_refused_with_its_outline() {
    let machine = Machine::new();
    let r1 = machine.repo("r1");
    let answer = machine.read(Some(&r1), &r1.join("src/long.ts")).unwrap();
    assert!(answer.starts_with("src/long.ts is"), "{answer}");
}

#[test]
fn a_read_from_a_folder_of_repositories_into_one_of_them_is_refused() {
    let machine = Machine::new();
    let long = machine.repo("r2").join("src/long.ts");
    assert!(machine.read(Some(&machine.dir()), &long).is_some());
}

#[test]
fn a_read_through_a_link_that_leads_out_runs() {
    let machine = Machine::new();
    let r1 = machine.repo("r1");
    std::os::unix::fs::symlink(machine.repo("r2"), r1.join("link")).unwrap();
    assert_eq!(machine.read(Some(&r1), &r1.join("link/src/long.ts")), None);
}

#[test]
fn a_read_without_an_absolute_cwd_runs() {
    let machine = Machine::new();
    let long = machine.repo("r1").join("src/long.ts");
    assert_eq!(machine.read(None, &long), None);
    assert_eq!(machine.read(Some(Path::new("r1")), &long), None);
}
