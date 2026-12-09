//! Whether an agent has codeglance's MCP server registered, and whether
//! the program it runs is there. Only the `codeglance` entry is looked at:
//! the other servers of the file and every environment in it stay unread
//! and unsaid.

use super::agents::{Agent, ServersFile};
use super::json_file::{Read, read};
use super::runs::Lookup;
use super::{Check, Probe};
use serde_json::Value;

/// The server's name in every agent's configuration.
pub const SERVER: &str = "codeglance";
const COMMAND: &str = "command";

pub struct McpProbe {
    name: String,
    file: Option<ServersFile>,
    add: &'static str,
    lookup: Lookup,
}

impl McpProbe {
    pub fn new(agent: &Agent, lookup: Lookup) -> McpProbe {
        McpProbe {
            name: format!("{} server", agent.name),
            file: agent.servers.clone(),
            add: agent.add_server,
            lookup,
        }
    }

    fn shown(&self, path: &std::path::Path) -> String {
        self.lookup.shown(path)
    }

    /// The check of codeglance's `entry`, found under `scope` of `file`.
    fn of_entry(&self, file: &str, scope: &str, entry: &Value) -> Check {
        let name = &self.name;
        let Some(command) = entry.get(COMMAND).and_then(Value::as_str) else {
            return Check::fail(
                name,
                format!("codeglance's entry in {file} names no command"),
                format!("remove it, then: {}", self.add),
            );
        };
        let context = format!("registered ({scope}) in {file}");
        self.lookup.check(name, &context, command)
    }
}

impl Probe for McpProbe {
    fn check(&self) -> Check {
        let name = &self.name;
        let Some(file) = &self.file else {
            return Check::warn(
                name,
                "unknown: no home directory to find its configuration under",
                "set HOME to your home directory",
            );
        };
        let shown = self.shown(&file.path);
        let value = match read(&file.path, file.format) {
            Read::Parsed(value) => value,
            Read::Missing => {
                return Check::warn(name, format!("not registered: no {shown}"), self.add);
            }
            Read::Unreadable(why) => {
                return Check::fail(
                    name,
                    format!("{shown} cannot be read: {why}"),
                    format!("make {shown} readable by you"),
                );
            }
            Read::Malformed(why) => {
                return Check::fail(name, format!("{shown} is {why}"), format!("fix {shown}"));
            }
        };
        let found = file.tables.iter().find_map(|(scope, keys)| {
            let table = keys.iter().try_fold(&value, |at, key| at.get(key))?;
            table.get(SERVER).map(|entry| (scope, entry))
        });
        match found {
            Some((scope, entry)) => self.of_entry(&shown, scope, entry),
            None => Check::warn(name, format!("not registered in {shown}"), self.add),
        }
    }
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
    use std::path::{Path, PathBuf};

    const OTHER_SECRET: &str = "other-server-token";

    /// A home with a runnable `codeglance` in its `bin`, which is the PATH.
    struct Home {
        dir: tempfile::TempDir,
    }

    impl Home {
        fn new() -> Home {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            fs::create_dir_all(&bin).unwrap();
            fs::write(bin.join(SERVER), "").unwrap();
            fs::set_permissions(bin.join(SERVER), fs::Permissions::from_mode(0o755)).unwrap();
            Home { dir }
        }

        fn path(&self) -> &Path {
            self.dir.path()
        }

        fn write(&self, rel: &str, text: &str) -> PathBuf {
            let file = self.path().join(rel);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, text).unwrap();
            file
        }

        /// Agent `n` (0 Claude, 1 Codex, 2 Antigravity), with this repository.
        fn check(&self, n: usize, root: Option<&Path>) -> Check {
            let places = Places {
                home: Some(self.path().to_path_buf()),
                ..Places::default()
            };
            let agent = &places.agents(root)[n];
            McpProbe::new(agent, self.lookup()).check()
        }

        /// The home's `bin` the PATH, its `codeglance` this binary.
        fn lookup(&self) -> Lookup {
            Lookup {
                path: Some(OsString::from(self.path().join("bin"))),
                home: Some(self.path().to_path_buf()),
                this: Some(self.path().join("bin").join(SERVER)),
            }
        }
    }

    fn claude(servers: Value) -> String {
        json!({ "mcpServers": servers, "oauthAccount": { "emailAddress": OTHER_SECRET } })
            .to_string()
    }

    #[test]
    fn a_registration_whose_program_runs_is_fine_and_shows_no_other_entry() {
        let home = Home::new();
        let others = json!({"other": {"command": "x", "env": {"TOKEN": OTHER_SECRET}}});
        let mut servers = others.clone();
        servers[SERVER] = json!({"type": "stdio", "command": SERVER, "args": ["serve"]});
        home.write(".claude.json", &claude(servers));
        let check = home.check(0, None);
        assert_eq!(check.state, State::Ok, "{check:?}");
        assert_eq!(
            check.detail,
            "registered (user scope) in ~/.claude.json: runs ~/bin/codeglance"
        );
        assert!(!format!("{check:?}").contains(OTHER_SECRET));
    }

    #[test]
    fn a_registration_of_another_codeglance_is_a_warning() {
        let home = Home::new();
        let other = home.path().join("dev/codeglance");
        fs::create_dir_all(other.parent().unwrap()).unwrap();
        fs::copy(home.path().join("bin/codeglance"), &other).unwrap();
        let text = claude(json!({SERVER: {"command": other.to_str().unwrap()}}));
        home.write(".claude.json", &text);
        let check = home.check(0, None);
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
    fn codex_s_toml_and_antigravity_s_json_are_read() {
        let home = Home::new();
        let bin = home.path().join("bin/codeglance");
        home.write(
            ".codex/config.toml",
            &format!(
                "[mcp_servers.codeglance]\ncommand = \"{}\"\nargs = [\"serve\"]\n",
                bin.display()
            ),
        );
        home.write(
            ".gemini/config/mcp_config.json",
            &claude(json!({SERVER: {"command": SERVER}})),
        );
        assert_eq!(
            home.check(1, None).state,
            State::Ok,
            "{:?}",
            home.check(1, None)
        );
        assert_eq!(
            home.check(2, None).state,
            State::Ok,
            "{:?}",
            home.check(2, None)
        );
    }

    #[test]
    fn a_registration_for_this_repository_only_is_found_in_its_project() {
        let home = Home::new();
        let root = Path::new("/r");
        let text = json!({"projects": {"/r": {"mcpServers": {SERVER: {"command": SERVER}}}}});
        home.write(".claude.json", &text.to_string());
        let check = home.check(0, Some(root));
        assert_eq!(check.state, State::Ok, "{check:?}");
        assert!(
            check.detail.contains("(local scope of this repository)"),
            "{}",
            check.detail
        );
        assert_eq!(home.check(0, None).state, State::Warn, "another folder's");
    }

    #[test]
    fn no_file_or_no_entry_is_a_warning_with_the_command_that_adds_it() {
        let home = Home::new();
        let missing = home.check(0, None);
        assert_eq!(missing.state, State::Warn);
        assert!(
            missing
                .detail
                .starts_with("not registered: no ~/.claude.json"),
            "{}",
            missing.detail
        );
        assert!(missing.hint.unwrap().starts_with("claude mcp add"));
        home.write(".claude.json", &claude(json!({"other": {"command": "x"}})));
        let absent = home.check(0, None);
        assert_eq!(
            (absent.state, absent.detail.as_str()),
            (State::Warn, "not registered in ~/.claude.json")
        );
    }

    #[test]
    fn a_command_that_is_missing_or_not_executable_is_a_failure() {
        let home = Home::new();
        home.write(
            ".claude.json",
            &claude(json!({SERVER: {"command": "/gone/codeglance"}})),
        );
        let gone = home.check(0, None);
        assert_eq!(gone.state, State::Fail);
        assert!(
            gone.detail.contains("`/gone/codeglance` is not found"),
            "{}",
            gone.detail
        );
        let plain = home.write("plain/codeglance", "");
        let text = claude(json!({SERVER: {"command": plain.to_str().unwrap()}}));
        home.write(".claude.json", &text);
        let blocked = home.check(0, None);
        assert_eq!(blocked.state, State::Fail);
        assert!(
            blocked
                .detail
                .ends_with("~/plain/codeglance is not executable"),
            "{}",
            blocked.detail
        );
        assert_eq!(blocked.hint.as_deref(), Some("chmod +x ~/plain/codeglance"));
    }

    #[test]
    fn an_entry_without_a_command_is_a_failure() {
        let home = Home::new();
        home.write(".claude.json", &claude(json!({SERVER: {"command": 7}})));
        let check = home.check(0, None);
        assert_eq!(check.state, State::Fail);
        assert!(
            check.detail.ends_with("names no command"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_malformed_or_unreadable_file_is_a_failure_not_a_panic() {
        let home = Home::new();
        let file = home.write(".claude.json", &format!("{{\"token\": {OTHER_SECRET}"));
        let malformed = home.check(0, None);
        assert_eq!(malformed.state, State::Fail);
        assert!(
            malformed
                .detail
                .starts_with("~/.claude.json is not valid JSON at line 1"),
            "{}",
            malformed.detail
        );
        assert!(!format!("{malformed:?}").contains(OTHER_SECRET));
        home.write(".codex/config.toml", "[mcp_servers\n");
        assert_eq!(home.check(1, None).state, State::Fail);
        fs::write(&file, "{}").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        let unreadable = home.check(0, None);
        assert_eq!(unreadable.state, State::Fail);
        assert!(
            unreadable.detail.contains("cannot be read"),
            "{}",
            unreadable.detail
        );
    }

    #[test]
    fn without_a_home_the_registration_is_unknown() {
        let agent = &Places::default().agents(None)[2];
        let check = McpProbe::new(agent, Lookup::default()).check();
        assert_eq!(check.state, State::Warn);
        assert!(check.detail.starts_with("unknown"), "{}", check.detail);
    }
}
