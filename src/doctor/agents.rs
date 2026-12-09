//! Where each agent keeps codeglance's server and hooks. codeglance itself
//! writes neither: `claude mcp add`, `codex mcp add` and `agy mcp add` write
//! the servers (envai's `codeglance on` runs them), and its README sets the
//! hooks up. These are those agents' own places, the ones envai reads the
//! servers back from; an agent whose folder cannot be told (no home and no
//! variable naming it) has none, and its checks say so.

use super::json_file::Format;
use crate::sessions::project::{DEFAULT_CONFIG, config_dir_of};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What moves everything Codex keeps.
pub const CODEX_HOME_ENV: &str = "CODEX_HOME";
const CODEX_DEFAULT: &str = ".codex";
/// Claude Code's servers and account, beside its configuration folder for
/// the usual one (`~/.claude.json`), inside it for any other.
const CLAUDE_ACCOUNT: &str = ".claude.json";
const CLAUDE_SETTINGS: &str = "settings.json";
const CLAUDE_SERVERS: &str = "mcpServers";
/// Claude Code's servers added in one folder only (local scope).
const CLAUDE_PROJECTS: &str = "projects";
const CODEX_CONFIG: &str = "config.toml";
const CODEX_SERVERS: &str = "mcp_servers";
const CODEX_HOOKS: &str = "hooks.json";
/// Antigravity's servers of every folder, and its global hooks.
const AGY_SERVERS: &str = ".gemini/config/mcp_config.json";
const AGY_HOOKS: &str = ".gemini/config/hooks.json";
/// Antigravity's hooks of one workspace.
const AGY_WORKSPACE_HOOKS: &str = ".agents/hooks.json";

/// The folders the agents' places are found from, read once from the
/// environment at the command line.
#[derive(Debug, Clone, Default)]
pub struct Places {
    pub home: Option<PathBuf>,
    /// `$CLAUDE_CONFIG_DIR`.
    pub claude_config: Option<OsString>,
    /// `$CODEX_HOME`.
    pub codex_home: Option<OsString>,
}

/// One place an agent may register codeglance's server: a file, and the
/// path of keys to a table of servers by name in it.
#[derive(Debug, Clone)]
pub struct ServersPlace {
    pub scope: &'static str,
    pub path: PathBuf,
    pub format: Format,
    pub keys: Vec<String>,
}

/// What one agent keeps where, and how a person sets each up.
#[derive(Debug, Clone)]
pub struct Agent {
    pub name: &'static str,
    /// Where its server may be registered, the one the agent goes by
    /// first; empty when none can be told.
    pub servers: Vec<ServersPlace>,
    /// Its hook files, the global one first; empty when none can be told.
    pub hooks: Vec<PathBuf>,
    pub add_server: &'static str,
    pub add_hooks: &'static str,
}

const USER_SCOPE: &str = "user scope";
const LOCAL_SCOPE: &str = "local scope of this repository";
const PROJECT_SCOPE: &str = "project scope";
/// Claude Code's servers of one repository, committed in it.
const CLAUDE_PROJECT_SERVERS: &str = ".mcp.json";
const EVERY_FOLDER: &str = "every folder";

impl Places {
    /// Claude Code, Codex and Antigravity, for the repository at `root`
    /// when there is one.
    pub fn agents(&self, root: Option<&Path>) -> Vec<Agent> {
        vec![self.claude(root), self.codex(root), self.antigravity(root)]
    }

    fn claude(&self, root: Option<&Path>) -> Agent {
        let config = config_dir_of(self.claude_config.clone(), self.home.clone());
        let usual = self.home.as_ref().map(|home| home.join(DEFAULT_CONFIG));
        let account = config.as_ref().map(|config| match (&usual, &self.home) {
            (Some(usual), Some(home)) if usual == config => home.join(CLAUDE_ACCOUNT),
            _ => config.join(CLAUDE_ACCOUNT),
        });
        let json = |scope, path: &Path, keys: &[&str]| ServersPlace {
            scope,
            path: path.to_path_buf(),
            format: Format::Json,
            keys: keys.iter().map(|key| key.to_string()).collect(),
        };
        // Claude Code goes by the local scope, then the project's, then the user's.
        let mut servers = Vec::new();
        if let (Some(account), Some(root)) = (&account, root) {
            let keys = [CLAUDE_PROJECTS, &root.to_string_lossy(), CLAUDE_SERVERS];
            servers.push(json(LOCAL_SCOPE, account, &keys));
        }
        if let Some(root) = root {
            let file = root.join(CLAUDE_PROJECT_SERVERS);
            servers.push(json(PROJECT_SCOPE, &file, &[CLAUDE_SERVERS]));
        }
        if let Some(account) = &account {
            servers.push(json(USER_SCOPE, account, &[CLAUDE_SERVERS]));
        }
        let global = config.map(|config| config.join(CLAUDE_SETTINGS));
        let project = root.map(|root| root.join(DEFAULT_CONFIG).join(CLAUDE_SETTINGS));
        Agent {
            name: "Claude Code",
            servers,
            hooks: global.into_iter().chain(project).collect(),
            add_server: "claude mcp add --scope user codeglance -- codeglance serve",
            add_hooks: "add `codeglance hook` to ~/.claude/settings.json (README: Add it to Claude Code)",
        }
    }

    fn codex(&self, root: Option<&Path>) -> Agent {
        let named = self.codex_home.clone().filter(|value| !value.is_empty());
        let home = named
            .map(PathBuf::from)
            .or_else(|| self.home.as_ref().map(|home| home.join(CODEX_DEFAULT)));
        let servers: Vec<ServersPlace> = home
            .iter()
            .map(|home| ServersPlace {
                scope: USER_SCOPE,
                path: home.join(CODEX_CONFIG),
                format: Format::Toml,
                keys: vec![CODEX_SERVERS.to_owned()],
            })
            .collect();
        let global = home.map(|home| home.join(CODEX_HOOKS));
        let project = root.map(|root| root.join(CODEX_DEFAULT).join(CODEX_HOOKS));
        Agent {
            name: "Codex",
            servers,
            hooks: global.into_iter().chain(project).collect(),
            add_server: "codex mcp add codeglance -- codeglance serve",
            add_hooks: "add `codeglance hook` to ~/.codex/hooks.json, then trust it with /hooks (README: Add it to Codex)",
        }
    }

    fn antigravity(&self, root: Option<&Path>) -> Agent {
        let servers = self.home.iter().map(|home| ServersPlace {
            scope: EVERY_FOLDER,
            path: home.join(AGY_SERVERS),
            format: Format::Json,
            keys: vec![CLAUDE_SERVERS.to_owned()],
        });
        let global = self.home.as_ref().map(|home| home.join(AGY_HOOKS));
        let project = root.map(|root| root.join(AGY_WORKSPACE_HOOKS));
        Agent {
            name: "Antigravity",
            servers: servers.collect(),
            hooks: global.into_iter().chain(project).collect(),
            add_server: "agy mcp add codeglance -- codeglance serve",
            add_hooks: "add `codeglance hook` to ~/.gemini/config/hooks.json (README: Antigravity)",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(claude: Option<&str>, codex: Option<&str>) -> Places {
        Places {
            home: Some(PathBuf::from("/h")),
            claude_config: claude.map(OsString::from),
            codex_home: codex.map(OsString::from),
        }
    }

    fn paths(agent: &Agent) -> (Option<PathBuf>, Vec<PathBuf>) {
        (
            agent.servers.last().map(|place| place.path.clone()),
            agent.hooks.clone(),
        )
    }

    #[test]
    fn the_usual_places_are_under_home() {
        let [claude, codex, agy] = places(None, None).agents(None).try_into().unwrap();
        let p = PathBuf::from;
        assert_eq!(
            paths(&claude),
            (
                Some(p("/h/.claude.json")),
                vec![p("/h/.claude/settings.json")]
            )
        );
        assert_eq!(
            paths(&codex),
            (
                Some(p("/h/.codex/config.toml")),
                vec![p("/h/.codex/hooks.json")]
            )
        );
        assert_eq!(
            paths(&agy),
            (
                Some(p("/h/.gemini/config/mcp_config.json")),
                vec![p("/h/.gemini/config/hooks.json")]
            )
        );
    }

    #[test]
    fn the_variables_move_claude_and_codex_and_the_repository_adds_its_own() {
        let root = Path::new("/r");
        let [claude, codex, agy] = places(Some("/c"), Some("/x"))
            .agents(Some(root))
            .try_into()
            .unwrap();
        let p = PathBuf::from;
        assert_eq!(
            paths(&claude),
            (
                Some(p("/c/.claude.json")),
                vec![p("/c/settings.json"), p("/r/.claude/settings.json")]
            )
        );
        let order: Vec<_> = claude
            .servers
            .iter()
            .map(|place| (place.scope, place.path.clone()))
            .collect();
        assert_eq!(
            order,
            [
                (LOCAL_SCOPE, p("/c/.claude.json")),
                (PROJECT_SCOPE, p("/r/.mcp.json")),
                (USER_SCOPE, p("/c/.claude.json")),
            ],
            "the local scope wins, then the project's"
        );
        assert_eq!(claude.servers[0].keys, ["projects", "/r", "mcpServers"]);
        assert_eq!(
            paths(&codex),
            (
                Some(p("/x/config.toml")),
                vec![p("/x/hooks.json"), p("/r/.codex/hooks.json")]
            )
        );
        assert_eq!(agy.hooks[1], p("/r/.agents/hooks.json"));
    }

    #[test]
    fn claude_config_set_to_the_usual_folder_keeps_the_usual_account_file() {
        let claude = places(Some("/h/.claude"), None).agents(None).remove(0);
        assert_eq!(claude.servers[0].path, PathBuf::from("/h/.claude.json"));
    }

    #[test]
    fn without_a_home_only_what_a_variable_names_is_known() {
        let none = Places::default();
        let [claude, codex, agy] = none.agents(None).try_into().unwrap();
        for agent in [&claude, &codex, &agy] {
            assert!(
                agent.servers.is_empty() && agent.hooks.is_empty(),
                "{}",
                agent.name
            );
        }
        let named = Places {
            home: None,
            ..places(Some("/c"), Some("/x"))
        };
        let [claude, codex, agy] = named.agents(None).try_into().unwrap();
        assert_eq!(claude.servers[0].path, PathBuf::from("/c/.claude.json"));
        assert_eq!(codex.servers[0].path, PathBuf::from("/x/config.toml"));
        assert!(agy.servers.is_empty());
    }
}
