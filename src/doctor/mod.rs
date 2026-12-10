//! `codeglance doctor`: when an agent's codeglance seems not to work, one
//! run says what is wrong and what to do. Each check is a `Probe` giving
//! one `Check`; the command only runs them (`checks`) and renders them
//! (`render`). Every probe is read only: it looks at files and folders,
//! never indexes, loads the model, writes or goes on the network, and an
//! agent's configuration is read only for codeglance's own entry, so the
//! other servers in it and their environments are never shown.

mod agents;
mod cache;
mod command;
mod hooks;
mod json_file;
mod mcp;
mod model;
pub mod render;
mod repository;
mod runs;
mod shown_path;
mod version;

pub use agents::{CODEX_HOME_ENV, Places};
pub use cache::CacheProbe;
pub use hooks::HookProbe;
pub use mcp::McpProbe;
pub use model::ModelProbe;
pub use repository::RepositoryProbe;
pub use runs::Lookup;
pub use version::VersionProbe;

use crate::repo::Root;
use serde::Serialize;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// How one check came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Works.
    Ok,
    /// Works, but something the person may want is missing.
    Warn,
    /// Broken: the exit status says so.
    Fail,
}

/// One line of the report: what was checked, how it came out, what was
/// seen and, unless it is fine, what to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub name: String,
    pub state: State,
    pub detail: String,
    pub hint: Option<String>,
}

impl Check {
    pub fn ok(name: &str, detail: impl Into<String>) -> Check {
        Check::new(name, State::Ok, detail.into(), None)
    }

    pub fn warn(name: &str, detail: impl Into<String>, hint: impl Into<String>) -> Check {
        Check::new(name, State::Warn, detail.into(), Some(hint.into()))
    }

    pub fn fail(name: &str, detail: impl Into<String>, hint: impl Into<String>) -> Check {
        Check::new(name, State::Fail, detail.into(), Some(hint.into()))
    }

    fn new(name: &str, state: State, detail: String, hint: Option<String>) -> Check {
        Check {
            name: name.to_owned(),
            state,
            detail,
            hint,
        }
    }
}

/// One thing the doctor looks at.
pub trait Probe {
    fn check(&self) -> Check;
}

/// What the process was started with, read once at the command line so
/// every probe is told rather than reading the environment itself.
pub struct Started {
    pub places: Places,
    pub model: Option<PathBuf>,
    pub tokenizer: Option<PathBuf>,
    pub model_env: Option<OsString>,
    pub path: Option<OsString>,
    /// This binary, which a registered command is compared with.
    pub this: Option<PathBuf>,
}

/// Every probe, in the order the report lists them, for a process
/// started as `started`, the repository found from `start` (`--repo` or
/// the current directory, as `serve` finds it).
pub fn probes(started: &Started, start: &Path) -> Vec<Box<dyn Probe>> {
    let root = Root::find(start).ok();
    let home = started.places.home.clone();
    let mut probes: Vec<Box<dyn Probe>> = vec![
        Box::new(RepositoryProbe::new(start, root.clone(), home.clone())),
        Box::new(CacheProbe::new(root.clone(), home.clone())),
        Box::new(ModelProbe {
            model: started.model.clone(),
            tokenizer: started.tokenizer.clone(),
            env: started.model_env.clone(),
            home: home.clone(),
            runs_here: crate::embed::RUNS_HERE,
        }),
    ];
    let dir = root.as_ref().map(|root| root.dir().to_path_buf());
    let lookup = Lookup {
        path: started.path.clone(),
        home: home.clone(),
        this: started.this.clone(),
    };
    for agent in started.places.agents(dir.as_deref()) {
        probes.push(Box::new(McpProbe::new(&agent, lookup.clone())));
        probes.push(Box::new(HookProbe::new(&agent, lookup.clone())));
    }
    probes.push(Box::new(VersionProbe));
    probes
}

/// Each probe's check, in order.
pub fn checks(probes: &[Box<dyn Probe>]) -> Vec<Check> {
    probes.iter().map(|probe| probe.check()).collect()
}

/// Whether nothing is broken: the exit status is 0 then, 1 otherwise.
pub fn healthy(checks: &[Check]) -> bool {
    checks.iter().all(|check| check.state != State::Fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failed_check_makes_the_report_unhealthy() {
        let fine = [Check::ok("a", "x"), Check::warn("b", "y", "z")];
        assert!(healthy(&fine));
        assert!(healthy(&[]));
        let broken = [Check::ok("a", "x"), Check::fail("c", "y", "z")];
        assert!(!healthy(&broken));
    }

    struct Fixed(State);

    impl Probe for Fixed {
        fn check(&self) -> Check {
            Check::new("fixed", self.0, String::new(), None)
        }
    }

    #[test]
    fn the_checks_come_in_the_order_of_the_probes() {
        let probes: Vec<Box<dyn Probe>> =
            vec![Box::new(Fixed(State::Fail)), Box::new(Fixed(State::Ok))];
        let states: Vec<State> = checks(&probes).iter().map(|c| c.state).collect();
        assert_eq!(states, [State::Fail, State::Ok]);
    }
}
