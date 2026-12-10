//! Whether an agent runs `codeglance hook`: an entry naming it in the
//! agent's global hook file or this repository's, wherever in the file
//! (each agent nests its events its own way), and whether its program is
//! there. Only codeglance's own commands are looked at.

use super::agents::Agent;
use super::command::{program_of, words};
use super::json_file::{Format, Read, read};
use super::mcp::SERVER;
use super::runs::Lookup;
use super::{Check, Probe};
use serde_json::Value;
use std::path::{Path, PathBuf};

const COMMAND: &str = "command";
const HOOK_WORD: &str = "hook";

pub struct HookProbe {
    name: String,
    files: Vec<PathBuf>,
    add: &'static str,
    lookup: Lookup,
}

impl HookProbe {
    pub fn new(agent: &Agent, lookup: Lookup) -> HookProbe {
        HookProbe {
            name: format!("{} hooks", agent.name),
            files: agent.hooks.clone(),
            add: agent.add_hooks,
            lookup,
        }
    }

    fn shown(&self, path: &Path) -> String {
        self.lookup.shown(path)
    }
}

impl Probe for HookProbe {
    fn check(&self) -> Check {
        let name = &self.name;
        if self.files.is_empty() {
            return Check::warn(
                name,
                "unknown: no home directory to find its hooks under",
                "set HOME to your home directory",
            );
        }
        let mut found = Vec::new();
        for file in &self.files {
            let shown = self.shown(file);
            match read(file, Format::Json) {
                Read::Missing => {}
                Read::Broken(broken) => {
                    return Check::fail(
                        name,
                        format!("{shown} {}", broken.why),
                        broken.hint(&shown),
                    );
                }
                Read::Parsed(value) => {
                    let commands = hook_commands(&value);
                    if let Some(first) = commands.first() {
                        found.push((shown, commands.len(), first.to_string()));
                    }
                }
            }
        }
        let Some((_, _, command)) = found.first() else {
            return Check::warn(name, "`codeglance hook` is not installed", self.add);
        };
        let at = found
            .iter()
            .map(|(file, count, _)| format!("{count} in {file}"))
            .collect::<Vec<_>>()
            .join(", ");
        self.lookup
            .check_program(name, &format!("installed, {at}"), &program_of(command))
    }
}

/// Every `command` anywhere in `value` that runs `codeglance hook`.
fn hook_commands(value: &Value) -> Vec<&str> {
    match value {
        Value::Object(map) => {
            let own = map
                .get(COMMAND)
                .and_then(Value::as_str)
                .filter(|command| is_hook(command));
            own.into_iter()
                .chain(map.values().flat_map(hook_commands))
                .collect()
        }
        Value::Array(items) => items.iter().flat_map(hook_commands).collect(),
        _ => Vec::new(),
    }
}

/// `codeglance hook` as two words side by side anywhere in `command`,
/// codeglance by its name or a path to it, so a wrapper running it counts,
/// and so does the guard envai writes in front of it.
fn is_hook(command: &str) -> bool {
    let words = words(command);
    words.windows(2).any(|pair| {
        let program = Path::new(&pair[0]).file_name();
        program.is_some_and(|name| name == SERVER) && pair[1] == HOOK_WORD
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::doctor::State;
    use crate::doctor::agents::Places;
    use serde_json::json;
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn runnable(file: &Path, mode: u32) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn write(file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn settings(command: &str) -> String {
        let entry = json!({"type": "command", "command": command});
        let other = json!({"type": "command", "command": "other --token secret"});
        json!({"hooks": {
            "PreToolUse": [{"matcher": "Read", "hooks": [entry, other]}],
            "SessionStart": [{"hooks": [entry]}],
        }})
        .to_string()
    }

    /// Agent `n` (0 Claude, 1 Codex, 2 Antigravity) in `home`, `bin` the PATH.
    fn check(home: &Path, n: usize, root: Option<&Path>) -> Check {
        runnable(&home.join("bin").join(SERVER), 0o755);
        let places = Places {
            home: Some(home.to_path_buf()),
            ..Places::default()
        };
        let agent = &places.agents(root)[n];
        let lookup = Lookup {
            path: Some(OsString::from(home.join("bin"))),
            home: Some(home.to_path_buf()),
            this: Some(home.join("bin").join(SERVER)),
        };
        HookProbe::new(agent, lookup).check()
    }

    #[test]
    fn installed_hooks_are_counted_and_their_program_found() {
        let home = tempfile::tempdir().unwrap();
        write(
            &home.path().join(".claude/settings.json"),
            &settings("codeglance hook"),
        );
        let check = check(home.path(), 0, None);
        assert_eq!(check.state, State::Ok, "{check:?}");
        assert_eq!(
            check.detail,
            "installed, 2 in ~/.claude/settings.json: runs ~/bin/codeglance"
        );
        assert!(!check.detail.contains("secret"));
    }

    fn guarded(program: &str) -> String {
        format!("command -v {program} >/dev/null 2>&1 || exit 0; exec {program} hook")
    }

    #[test]
    fn a_guarded_hook_runs_codeglance_as_the_plain_one_does() {
        let home = tempfile::tempdir().unwrap();
        let program = home.path().join("bin").join(SERVER);
        let command = guarded(&program.display().to_string());
        write(
            &home.path().join(".claude/settings.json"),
            &settings(&command),
        );
        let check = check(home.path(), 0, None);
        assert_eq!(check.state, State::Ok, "{check:?}");
        assert!(
            check.detail.ends_with("runs ~/bin/codeglance"),
            "{}",
            check.detail
        );
        assert!(check.detail.contains("installed, 2 in"), "{}", check.detail);
        let bare = guarded(SERVER);
        write(&home.path().join(".claude/settings.json"), &settings(&bare));
        assert_eq!(check_state(home.path()), State::Ok, "on PATH");
    }

    fn check_state(home: &Path) -> State {
        check(home, 0, None).state
    }

    #[test]
    fn a_guarded_hook_at_a_path_with_a_space_or_a_quote_is_checked_there() {
        for dir in ["my bin", "it's"] {
            let home = tempfile::tempdir().unwrap();
            let program = home.path().join(dir).join(SERVER);
            runnable(&program, 0o755);
            let quoted = format!("'{}'", program.display().to_string().replace('\'', r"'\''"));
            write(
                &home.path().join(".claude/settings.json"),
                &settings(&guarded(&quoted)),
            );
            let places = Places {
                home: Some(home.path().to_path_buf()),
                ..Places::default()
            };
            let lookup = Lookup {
                path: None,
                home: Some(home.path().to_path_buf()),
                this: Some(program.clone()),
            };
            let check = HookProbe::new(&places.agents(None)[0], lookup).check();
            assert_eq!(check.state, State::Ok, "{dir}: {check:?}");
            assert!(check.detail.ends_with(&format!("runs ~/{dir}/codeglance")));
        }
    }

    #[test]
    fn a_guarded_hook_whose_program_is_gone_is_a_failure() {
        let home = tempfile::tempdir().unwrap();
        write(
            &home.path().join(".claude/settings.json"),
            &settings(&guarded("/gone/codeglance")),
        );
        let check = check(home.path(), 0, None);
        assert_eq!(check.state, State::Fail, "{check:?}");
        assert!(
            check
                .detail
                .ends_with("`/gone/codeglance` is not found (as a path, or on PATH)"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_hook_of_another_codeglance_is_a_warning() {
        let home = tempfile::tempdir().unwrap();
        let other = home.path().join("dev/codeglance");
        runnable(&other, 0o755);
        let hook = format!("{} hook", other.display());
        write(&home.path().join(".claude/settings.json"), &settings(&hook));
        let check = check(home.path(), 0, None);
        assert_eq!(check.state, State::Warn, "{check:?}");
        assert!(
            check
                .detail
                .ends_with("runs another codeglance than this one (~/dev/codeglance)"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_hook_run_through_another_program_is_a_warning_not_checked() {
        let home = tempfile::tempdir().unwrap();
        runnable(&home.path().join("bin/envai"), 0o755);
        let hook = "envai run -- codeglance hook --as x";
        write(&home.path().join(".claude/settings.json"), &settings(hook));
        let check = check(home.path(), 0, None);
        assert_eq!(check.state, State::Warn, "{check:?}");
        assert!(
            check
                .detail
                .ends_with("runs through ~/bin/envai, not checked"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_device_where_the_repository_s_hooks_go_is_a_failure_not_a_hang() {
        let (home, repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(repo.path().join(".claude")).unwrap();
        let file = repo.path().join(".claude/settings.json");
        std::os::unix::fs::symlink("/dev/zero", &file).unwrap();
        let check = check(home.path(), 0, Some(repo.path()));
        assert_eq!(check.state, State::Fail, "{check:?}");
        assert!(
            check.detail.ends_with("is not a regular file"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn codex_s_hooks_and_antigravity_s_named_block_are_found() {
        let home = tempfile::tempdir().unwrap();
        write(
            &home.path().join(".codex/hooks.json"),
            &settings("codeglance hook"),
        );
        let agy = json!({"codeglance": {"PreToolUse": [{"matcher": "*", "hooks": [
            {"type": "command", "command": "codeglance hook", "timeout": 10}]}]}});
        write(
            &home.path().join(".gemini/config/hooks.json"),
            &agy.to_string(),
        );
        assert_eq!(check(home.path(), 1, None).state, State::Ok);
        assert!(
            check(home.path(), 2, None)
                .detail
                .starts_with("installed, 1 in")
        );
    }

    #[test]
    fn the_repository_s_own_hook_file_counts_too() {
        let (home, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(
            &root.path().join(".claude/settings.json"),
            &settings("codeglance hook"),
        );
        let check = check(home.path(), 0, Some(root.path()));
        assert_eq!(check.state, State::Ok, "{check:?}");
    }

    #[test]
    fn no_file_or_no_codeglance_entry_is_a_warning_with_the_way_to_add_it() {
        let home = tempfile::tempdir().unwrap();
        let none = check(home.path(), 0, None);
        assert_eq!(none.state, State::Warn);
        assert!(none.hint.unwrap().contains("settings.json"));
        write(
            &home.path().join(".claude/settings.json"),
            &settings("codeglance serve"),
        );
        assert_eq!(
            check(home.path(), 0, None).state,
            State::Warn,
            "not the hook"
        );
    }

    #[test]
    fn a_hook_whose_program_is_missing_or_not_executable_is_a_failure() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join(".claude/settings.json");
        write(&file, &settings("/gone/codeglance hook"));
        let gone = check(home.path(), 0, None);
        assert_eq!(gone.state, State::Fail);
        assert!(
            gone.detail
                .ends_with("`/gone/codeglance` is not found (as a path, or on PATH)"),
            "{}",
            gone.detail
        );
        let plain = home.path().join("plain/codeglance");
        runnable(&plain, 0o644);
        write(&file, &settings(&format!("{} hook", plain.display())));
        let blocked = check(home.path(), 0, None);
        assert_eq!(blocked.state, State::Fail);
        assert!(
            blocked.detail.ends_with("is not executable"),
            "{}",
            blocked.detail
        );
    }

    #[test]
    fn a_malformed_or_unreadable_hook_file_is_a_failure_not_a_panic() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join(".claude/settings.json");
        write(&file, "{\"hooks\": [");
        let malformed = check(home.path(), 0, None);
        assert_eq!(malformed.state, State::Fail);
        assert!(
            malformed.detail.contains("is not valid JSON"),
            "{}",
            malformed.detail
        );
        write(&file, "{}");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(check(home.path(), 0, None).state, State::Fail);
    }

    #[test]
    fn without_a_home_the_hooks_are_unknown() {
        let agent = &Places::default().agents(None)[0];
        let check = HookProbe::new(agent, Lookup::default()).check();
        assert_eq!(check.state, State::Warn);
        assert!(check.detail.starts_with("unknown"));
    }

    #[test]
    fn only_codeglance_hook_is_codeglance_s_hook() {
        assert!(is_hook("codeglance hook"));
        assert!(is_hook("/opt/bin/codeglance hook"));
        assert!(is_hook("envai run -- codeglance hook"));
        assert!(!is_hook("codeglance serve"));
        assert!(!is_hook("codeglance x hook"));
        assert!(!is_hook("notcodeglance hook"));
        assert!(!is_hook("codeglance"));
        assert!(is_hook(&guarded("/opt/bin/codeglance")));
        assert!(is_hook(&guarded("'/a b/codeglance'")));
        assert!(!is_hook(
            "command -v x >/dev/null 2>&1 || exit 0; exec x serve"
        ));
        assert!(!is_hook(""));
    }
}
