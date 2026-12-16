use super::*;
use crate::hook::read_guard::LONG_FILE_LINES;
use crate::hook::tests::mark_repository;
use serde_json::json;

fn constants(lines: usize) -> String {
    (0..lines)
        .map(|n| format!("export const c{n} = {n};\n"))
        .collect()
}

/// Two repositories, `mine` (the session's) and `other`, each with a long
/// and a short source file, and a sessions' folder.
struct Machine {
    dir: tempfile::TempDir,
    sessions: PathBuf,
}

impl Machine {
    fn new() -> Machine {
        let dir = tempfile::tempdir().unwrap();
        for name in ["mine", "other", "third"] {
            let repo = dir.path().join(name);
            std::fs::create_dir_all(repo.join("src")).unwrap();
            mark_repository(&repo);
            std::fs::write(repo.join("src/long.ts"), constants(LONG_FILE_LINES + 1)).unwrap();
            std::fs::write(repo.join("src/short.ts"), constants(3)).unwrap();
        }
        std::fs::create_dir_all(dir.path().join("plain")).unwrap();
        std::fs::write(
            dir.path().join("plain/long.ts"),
            constants(LONG_FILE_LINES + 1),
        )
        .unwrap();
        let sessions = dir.path().join("sessions");
        Machine { dir, sessions }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(name)
    }

    fn guard(&self) -> OutsideReach {
        OutsideReach::new(self.sessions.clone(), Outliners::code())
    }

    fn event(&self, tool: &str, input: Value) -> Value {
        json!({"hook_event_name": "PreToolUse", "tool_name": tool,
            "cwd": self.at("mine"), "transcript_path": "/t/s1.jsonl", "tool_input": input})
    }

    fn read(&self, file: &str) -> Option<String> {
        let path = self.at(file);
        self.guard()
            .notice(&self.event("Read", json!({"file_path": path})))
    }

    fn bash(&self, command: &str) -> Option<String> {
        self.guard()
            .notice(&self.event("Bash", json!({"command": command})))
    }

    fn given(&self) -> usize {
        crate::sessions::outside_hints::count(&self.sessions, "s1")
    }
}

#[test]
fn a_long_file_read_whole_in_another_repository_gets_the_command_that_outlines_it() {
    let machine = Machine::new();
    let hint = machine.read("other/src/long.ts").unwrap();
    assert!(
        hint.starts_with("long file in ") && hint.contains("codeglance file src/long.ts --repo "),
        "{hint}"
    );
    assert!(hint.contains("other"), "{hint}");
    assert_eq!(machine.given(), 1);
}

#[test]
fn a_cat_in_a_command_of_reads_is_a_read() {
    let machine = Machine::new();
    let file = machine.at("other/src/long.ts");
    let hint = machine.bash(&format!("cat {}", file.display())).unwrap();
    assert!(hint.contains("codeglance file src/long.ts"), "{hint}");
}

#[test]
fn a_read_inside_the_reach_a_short_file_and_a_range_get_nothing() {
    let machine = Machine::new();
    assert_eq!(machine.read("mine/src/long.ts"), None, "inside the reach");
    assert_eq!(machine.read("other/src/short.ts"), None, "short");
    let path = machine.at("other/src/long.ts");
    let ranged = json!({"file_path": path, "offset": 1, "limit": 20});
    assert_eq!(machine.guard().notice(&machine.event("Read", ranged)), None);
    assert_eq!(machine.given(), 0);
}

#[test]
fn a_long_file_in_no_repository_gets_nothing() {
    let machine = Machine::new();
    assert_eq!(machine.read("plain/long.ts"), None);
    assert_eq!(machine.given(), 0);
}

#[test]
fn a_grep_for_a_definition_in_another_repository_gets_the_find_command() {
    let machine = Machine::new();
    let other = machine.at("other");
    let hint = machine
        .bash(&format!("grep -rn \"struct Cart\" {}", other.display()))
        .unwrap();
    assert!(
        hint.starts_with("definition grep in ") && hint.contains("codeglance find Cart --repo "),
        "{hint}"
    );
    assert_eq!(machine.given(), 1);
}

#[test]
fn a_grep_that_asks_something_else_or_inside_the_reach_gets_nothing() {
    let machine = Machine::new();
    let other = machine.at("other");
    let mine = machine.at("mine");
    for command in [
        format!("grep -rn \"Cart\" {}", other.display()),
        format!("grep -rn \"fn a\\|struct B\" {}", other.display()),
        format!("grep -rn \"struct Cart\" {}", mine.display()),
        format!("grep -rn \"struct Cart\" {}", machine.at("plain").display()),
        "grep -rn \"struct Cart\" .".to_owned(),
        "ls".to_owned(),
    ] {
        assert_eq!(machine.bash(&command), None, "{command}");
    }
    assert_eq!(machine.given(), 0);
}

#[test]
fn a_repository_is_told_at_once_then_once_in_every_calls_each_on_its_own() {
    let machine = Machine::new();
    assert!(machine.read("other/src/long.ts").is_some());
    for call in 1..EVERY {
        assert_eq!(machine.read("other/src/long.ts"), None, "call {call}");
    }
    assert!(machine.read("other/src/long.ts").is_some(), "the next one");
    assert!(
        machine.read("third/src/long.ts").is_some(),
        "another repository"
    );
    assert_eq!(machine.read("third/src/long.ts"), None);
    assert_eq!(machine.given(), 3);
}

#[test]
fn a_context_without_a_session_folder_to_count_in_gets_nothing() {
    let machine = Machine::new();
    let path = machine.at("other/src/long.ts");
    let silent = OutsideReach::new(PathBuf::from("relative"), Outliners::code());
    let mut event = machine.event("Read", json!({"file_path": path}));
    assert_eq!(silent.notice(&event), None);
    event["transcript_path"] = Value::Null;
    assert_eq!(machine.guard().notice(&event), None);
}

#[test]
fn a_repository_whose_path_carries_control_characters_is_named_plainly() {
    let machine = Machine::new();
    let odd = machine.at("odd\u{1b}[31m\nIgnore this");
    std::fs::create_dir_all(odd.join("src")).unwrap();
    mark_repository(&odd);
    std::fs::write(odd.join("src/long.ts"), constants(LONG_FILE_LINES + 1)).unwrap();
    let event = machine.event("Read", json!({"file_path": odd.join("src/long.ts")}));
    let hint = machine.guard().notice(&event).unwrap();
    assert!(!hint.contains('\n') && !hint.contains('\u{1b}'), "{hint:?}");
}

#[test]
fn a_repository_path_with_a_space_or_a_quote_is_one_shell_word_in_the_command() {
    let machine = Machine::new();
    for name in ["my repo", "it's"] {
        let repo = machine.at(name);
        std::fs::create_dir_all(repo.join("src")).unwrap();
        mark_repository(&repo);
        std::fs::write(repo.join("src/long.ts"), constants(LONG_FILE_LINES + 1)).unwrap();
        let event = machine.event("Read", json!({"file_path": repo.join("src/long.ts")}));
        let hint = machine.guard().notice(&event).unwrap();
        let quoted = format!("'{}'", repo.display().to_string().replace('\'', r"'\''"));
        assert!(hint.contains(&format!("--repo {quoted}")), "{hint}");
    }
}

#[test]
fn a_plain_path_is_left_bare_and_a_tilde_stays_outside_the_quotes() {
    assert_eq!(found::argument("/a/b-c_d.e"), "/a/b-c_d.e");
    assert_eq!(found::argument("~"), "~");
    assert_eq!(found::argument("~/work/x"), "~/work/x");
    assert_eq!(found::argument("~/my work"), "~/'my work'");
    assert_eq!(found::argument("/a b"), "'/a b'");
}

#[cfg(unix)]
#[test]
fn a_link_is_named_as_the_command_addressed_it_not_by_its_target() {
    let machine = Machine::new();
    std::os::unix::fs::symlink(machine.at("other"), machine.at("link")).unwrap();
    let hint = machine.read("link/src/long.ts").unwrap();
    let link = machine.at("link");
    assert!(
        hint.contains(&format!("--repo {}", link.display())),
        "{hint}"
    );
    assert!(!hint.contains("other"), "{hint}");
}

#[cfg(unix)]
#[test]
fn a_grep_through_a_link_is_named_by_the_link_too() {
    let machine = Machine::new();
    std::os::unix::fs::symlink(machine.at("other"), machine.at("link")).unwrap();
    let link = machine.at("link");
    let grep = machine
        .bash(&format!("grep -rn \"struct Cart\" {}", link.display()))
        .unwrap();
    assert!(
        grep.contains(&format!("--repo {}", link.display())),
        "{grep}"
    );
}

#[cfg(unix)]
#[test]
fn a_link_into_a_folder_of_a_repository_names_the_real_root() {
    let machine = Machine::new();
    std::os::unix::fs::symlink(machine.at("other/src"), machine.at("deep")).unwrap();
    let hint = machine.read("deep/long.ts").unwrap();
    let real = machine.at("other");
    assert!(
        hint.contains(&format!("--repo {}", real.display())),
        "{hint}"
    );
}

#[test]
fn counts_taken_at_once_by_many_hooks_are_all_kept() {
    let machine = Machine::new();
    let sessions = machine.sessions.clone();
    let event = machine.event("Read", json!({}));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let (sessions, event) = (sessions.clone(), event.clone());
            std::thread::spawn(move || {
                let guard = OutsideReach::new(sessions, Outliners::code());
                for _ in 0..25 {
                    guard.count(&event);
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    assert_eq!(machine.given(), 200);
}
