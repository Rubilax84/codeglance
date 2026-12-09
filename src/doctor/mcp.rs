//! Whether an agent has codeglance's MCP server registered, and whether
//! the program it runs is there. Only the `codeglance` entry is looked at:
//! the other servers of the file and every environment in it stay unread
//! and unsaid.

use super::agents::{Agent, ServersPlace};
use super::json_file::{Read, read};
use super::runs::Lookup;
use super::{Check, Probe};
use crate::shown::echoed;
use serde_json::Value;
use std::path::PathBuf;

/// The server's name in every agent's configuration.
pub const SERVER: &str = "codeglance";
const COMMAND: &str = "command";

pub struct McpProbe {
    name: String,
    places: Vec<ServersPlace>,
    add: &'static str,
    lookup: Lookup,
}

/// codeglance's entry, where it was found.
struct Found {
    scope: &'static str,
    file: String,
    entry: Value,
}

impl Found {
    /// The program its command runs, the first word alone.
    fn program(&self) -> Option<&str> {
        let command = self.entry.get(COMMAND).and_then(Value::as_str)?;
        command.split_whitespace().next()
    }
}

impl McpProbe {
    pub fn new(agent: &Agent, lookup: Lookup) -> McpProbe {
        McpProbe {
            name: format!("{} server", agent.name),
            places: agent.servers.clone(),
            add: agent.add_server,
            lookup,
        }
    }

    /// Each distinct file of the places, read once, in order; the first
    /// that cannot be read as the failed check.
    fn files(&self) -> Result<Vec<(PathBuf, Option<Value>)>, Check> {
        let mut files: Vec<(PathBuf, Option<Value>)> = Vec::new();
        for place in &self.places {
            if files.iter().any(|(path, _)| *path == place.path) {
                continue;
            }
            let value = match read(&place.path, place.format) {
                Read::Missing => None,
                Read::Parsed(value) => Some(value),
                Read::Broken(broken) => {
                    let shown = self.lookup.shown(&place.path);
                    let detail = format!("{shown} {}", broken.why);
                    return Err(Check::fail(&self.name, detail, broken.hint(&shown)));
                }
            };
            files.push((place.path.clone(), value));
        }
        Ok(files)
    }

    /// The check of codeglance's entry the agent goes by.
    fn of_entry(&self, found: &Found) -> Check {
        let (name, file) = (&self.name, &found.file);
        let Some(command) = found.entry.get(COMMAND).and_then(Value::as_str) else {
            return Check::fail(
                name,
                format!("codeglance's entry in {file} names no command"),
                format!("remove it, then: {}", self.add),
            );
        };
        let context = format!("registered ({}) in {file}", found.scope);
        self.lookup.check(name, &context, command)
    }
}

impl Probe for McpProbe {
    fn check(&self) -> Check {
        let name = &self.name;
        if self.places.is_empty() {
            return Check::warn(
                name,
                "unknown: no home directory to find its configuration under",
                "set HOME to your home directory",
            );
        }
        let files = match self.files() {
            Ok(files) => files,
            Err(failed) => return failed,
        };
        let found: Vec<Found> = self
            .places
            .iter()
            .filter_map(|place| {
                let (_, value) = files.iter().find(|(path, _)| *path == place.path)?;
                let table = place
                    .keys
                    .iter()
                    .try_fold(value.as_ref()?, |at, key| at.get(key))?;
                Some(Found {
                    scope: place.scope,
                    file: self.lookup.shown(&place.path),
                    entry: table.get(SERVER)?.clone(),
                })
            })
            .collect();
        let Some(first) = found.first() else {
            let there: Vec<String> = files
                .iter()
                .filter(|(_, value)| value.is_some())
                .map(|(path, _)| self.lookup.shown(path))
                .collect();
            let detail = match there.is_empty() {
                true => format!("not registered: no {}", self.lookup.shown(&files[0].0)),
                false => format!("not registered in {}", there.join(", ")),
            };
            return Check::warn(name, detail, self.add);
        };
        let mut check = self.of_entry(first);
        let overridden = found[1..]
            .iter()
            .find(|other| other.program() != first.program());
        if let Some(other) = overridden {
            let program = other
                .program()
                .map_or("no command".into(), |p| format!("`{}`", echoed(p)));
            check.detail.push_str(&format!(
                "; it overrides the {} entry in {}, which runs {program}",
                other.scope, other.file
            ));
        }
        check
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
    fn the_local_scope_wins_over_the_user_s_and_both_are_said_when_they_differ() {
        let home = Home::new();
        let dev = home.write("dev/codeglance", "");
        fs::set_permissions(&dev, fs::Permissions::from_mode(0o755)).unwrap();
        let root = Path::new("/r");
        let text = |local: &str| {
            json!({
                "mcpServers": {SERVER: {"command": SERVER}},
                "projects": {"/r": {"mcpServers": {SERVER: {"command": local}}}},
            })
            .to_string()
        };
        home.write(".claude.json", &text(dev.to_str().unwrap()));
        let check = home.check(0, Some(root));
        assert_eq!(check.state, State::Warn, "{check:?}");
        assert_eq!(
            check.detail,
            "registered (local scope of this repository) in ~/.claude.json: runs another \
             codeglance than this one (~/dev/codeglance); it overrides the user scope entry \
             in ~/.claude.json, which runs `codeglance`"
        );
        home.write(".claude.json", &text(SERVER));
        let same = home.check(0, Some(root));
        assert_eq!(same.state, State::Ok, "{same:?}");
        assert!(!same.detail.contains("overrides"), "{}", same.detail);
    }

    #[test]
    fn the_repository_s_mcp_json_wins_over_the_user_scope() {
        let home = Home::new();
        let repo = tempfile::tempdir().unwrap();
        home.write(
            ".claude.json",
            &claude(json!({SERVER: {"command": "/gone/codeglance"}})),
        );
        let project = json!({"mcpServers": {SERVER: {"command": SERVER}}});
        fs::write(repo.path().join(".mcp.json"), project.to_string()).unwrap();
        let check = home.check(0, Some(repo.path()));
        assert_eq!(check.state, State::Ok, "{check:?}");
        assert!(
            check.detail.starts_with("registered (project scope) in "),
            "{}",
            check.detail
        );
        assert!(
            check.detail.ends_with("which runs `/gone/codeglance`"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_device_where_the_repository_s_mcp_json_goes_is_a_failure_not_a_hang() {
        let home = Home::new();
        let repo = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/dev/zero", repo.path().join(".mcp.json")).unwrap();
        let check = home.check(0, Some(repo.path()));
        assert_eq!(check.state, State::Fail, "{check:?}");
        assert!(
            check.detail.ends_with(".mcp.json is not a regular file"),
            "{}",
            check.detail
        );
        assert!(check.hint.unwrap().starts_with("put a regular file at"));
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
