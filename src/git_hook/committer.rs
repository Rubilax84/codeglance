//! Who makes a commit, as the board knows its claims: the name given in
//! `CODEGLANCE_AS` (the `--as` of a claim made on the command line), and
//! the processes above the hook. A server's claim is the committer's own
//! when that server, or the agent that started it (its mark's parent),
//! is one of them: the agent runs git, git runs the hook.

use crate::board::{Entry, Marks};
use std::collections::HashMap;
use std::process::Command;

/// The variable naming the committer's seat on the board.
pub const AS_ENV: &str = "CODEGLANCE_AS";
/// How far up the processes are followed: a shell, git and an agent's
/// own few are well within it, and a loop of pids ends there.
const ANCESTORS_MAX: usize = 64;
/// What a subagent's seat adds after its session's name.
const HELPER_MARK: &str = " / ";

pub struct Committer {
    name: Option<String>,
    ancestors: Vec<u32>,
}

impl Committer {
    pub fn new(name: Option<String>, ancestors: Vec<u32>) -> Committer {
        let name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        Committer { name, ancestors }
    }

    /// This process: the name from the environment, the processes above
    /// it from `ps` (one call); none when it cannot say.
    pub fn current() -> Committer {
        let me = std::process::id();
        let parents = parents().unwrap_or_default();
        let ancestors = ancestors(me, |pid| parents.get(&pid).copied());
        Committer::new(std::env::var(AS_ENV).ok(), ancestors)
    }

    /// Whether `claim` is the committer's, the server's mark read from
    /// `marks` of the board it is on.
    pub fn owns(&self, claim: &Entry, marks: &Marks) -> bool {
        let named = self.name.as_deref().is_some_and(|name| {
            claim
                .by
                .strip_prefix(name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(HELPER_MARK))
        });
        let above = |pid: u32| self.ancestors.contains(&pid);
        named
            || claim
                .pid
                .is_some_and(|pid| above(pid) || marks.parent_of(pid).is_some_and(above))
    }
}

/// `start`'s parent, its parent's and so on up to the first process,
/// `parent_of` asked for each, at most `ANCESTORS_MAX`.
pub fn ancestors(start: u32, parent_of: impl Fn(u32) -> Option<u32>) -> Vec<u32> {
    let mut found = Vec::new();
    let mut at = start;
    while let Some(parent) = parent_of(at) {
        if parent <= 1 || found.contains(&parent) || found.len() == ANCESTORS_MAX {
            break;
        }
        found.push(parent);
        at = parent;
    }
    found
}

/// Every process's parent, from one `ps`.
fn parents() -> Option<HashMap<u32, u32>> {
    let mut ps = Command::new("ps");
    ps.args(["-A", "-o", "pid=", "-o", "ppid="]);
    let table = crate::process::output(ps, crate::repo::HOOK_LIMIT)?;
    Some(parse_parents(&table))
}

/// `  12   1\n  40  12` as pid to parent; a line that is not two numbers
/// is left out.
fn parse_parents(table: &str) -> HashMap<u32, u32> {
    table
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(str::parse::<u32>);
            match (numbers.next(), numbers.next(), numbers.next()) {
                (Some(Ok(pid)), Some(Ok(parent)), None) => Some((pid, parent)),
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(by: &str, pid: Option<u32>) -> Entry {
        Entry::claim(by, vec!["a.rs".into()], "", 0, 10, pid).unwrap()
    }

    #[test]
    fn processes_are_followed_up_to_the_first_without_a_loop_or_an_end() {
        let table = HashMap::from([(10, 9), (9, 8), (8, 1)]);
        assert_eq!(ancestors(10, |pid| table.get(&pid).copied()), [9, 8]);
        assert!(ancestors(7, |pid| table.get(&pid).copied()).is_empty());
        let looped = HashMap::from([(10, 9), (9, 10)]);
        assert_eq!(ancestors(10, |pid| looped.get(&pid).copied()), [9, 10]);
        let endless = ancestors(1_000, |pid| Some(pid + 1));
        assert_eq!(endless.len(), ANCESTORS_MAX);
    }

    #[test]
    fn ps_lines_are_read_as_pid_and_parent() {
        let table = parse_parents("  12     1\n  40 12\nPID PPID\n 7 3 x\n\n");
        assert_eq!(table, HashMap::from([(12, 1), (40, 12)]));
    }

    #[test]
    fn the_running_process_has_ancestors() {
        assert!(!Committer::current().ancestors.is_empty());
    }

    #[test]
    fn a_claim_is_own_by_its_name_its_server_or_the_agent_above() {
        let dir = tempfile::tempdir().unwrap();
        let marks = Marks::of(dir.path());
        let me = Committer::new(Some(" cli ".into()), vec![40, 30]);
        assert!(me.owns(&claim("cli", None), &marks), "the name, trimmed");
        assert!(me.owns(&claim("cli / helper", None), &marks), "its helper");
        assert!(!me.owns(&claim("client", None), &marks), "a longer name");
        assert!(!me.owns(&claim("codex 7", None), &marks));
        assert!(
            me.owns(&claim("codex 30", Some(30)), &marks),
            "a server above"
        );
        assert!(!me.owns(&claim("codex 99", Some(99)), &marks), "no mark");
        std::fs::create_dir_all(dir.path().join("present")).unwrap();
        let mark = |pid: u32, parent: u32| {
            let text = format!(r#"{{"by":"codex {pid}","pid":{pid},"since":0,"parent":{parent}}}"#);
            std::fs::write(dir.path().join("present").join(pid.to_string()), text).unwrap();
        };
        mark(99, 40);
        mark(98, 12);
        assert!(
            me.owns(&claim("codex 99", Some(99)), &marks),
            "its agent above"
        );
        assert!(
            !me.owns(&claim("codex 98", Some(98)), &marks),
            "another agent's"
        );
        let nameless = Committer::new(Some("  ".into()), vec![]);
        assert!(!nameless.owns(&claim("", None), &marks), "no name is none");
        assert!(!Committer::new(None, vec![]).owns(&claim("cli", None), &marks));
    }
}
