//! The tools an agent may be allowed without asking: those that only read.
//! An agent's launcher script lists the server's tools in its permission
//! rules, and a list typed by hand drifted from the tools the server has.
//! Here it is read from the tools' own annotations, so a new read-only tool
//! is in it without anyone remembering to add it.

use super::Server;
use anyhow::{Result, ensure};
use rmcp::handler::server::router::tool::ToolRouter;

/// A server name goes into JSON and into a permission rule: these only.
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Every tool the server can list, search_code and the board included; no
/// repository, no index and no seat is needed to build it.
pub(super) fn every_router() -> ToolRouter<Server> {
    let mut router = Server::structure_router();
    router.merge(Server::board_router());
    router.merge(Server::review_router());
    router.merge(Server::dead_router());
    router
}

/// The names of the tools that declare they only read, sorted.
pub fn read_only_tools() -> Vec<String> {
    names_reading(&every_router())
}

fn names_reading(router: &ToolRouter<Server>) -> Vec<String> {
    router
        .list_all()
        .into_iter()
        .filter(|tool| {
            tool.annotations
                .as_ref()
                .is_some_and(|hints| hints.read_only_hint == Some(true))
        })
        .map(|tool| tool.name.into_owned())
        .collect()
}

/// `mcp(<server>/<tool>)` for each read-only tool, as Antigravity names
/// an allowed MCP tool; refuses a server name outside `[A-Za-z0-9_-]`.
pub fn allow_rules(server: &str) -> Result<Vec<String>> {
    ensure!(
        !server.is_empty() && server.chars().all(is_name_char),
        "a server name is letters, digits, `_` and `-` only, got `{server}`"
    );
    Ok(read_only_tools()
        .into_iter()
        .map(|tool| format!("mcp({server}/{tool})"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_read_only_tools_are_listed_by_name_and_sorted() {
        let tools = read_only_tools();
        for name in ["review_diff", "find_symbol", "dead_code", "map_file"] {
            assert!(tools.iter().any(|tool| tool == name), "{name} in {tools:?}");
        }
        assert!(tools.is_sorted(), "{tools:?}");
    }

    /// The tools agy may run with nobody asked, by name: adding one is a
    /// decision, never a side effect of a copied annotation.
    #[test]
    fn the_unattended_tools_are_exactly_these() {
        assert_eq!(
            read_only_tools(),
            [
                "dead_code",
                "find_symbol",
                "list_projects",
                "map_file",
                "map_project",
                "read_symbol",
                "review_diff",
                "search_code",
            ]
        );
    }

    #[test]
    fn a_tool_that_writes_is_never_listed() {
        let router = every_router();
        let listed = read_only_tools();
        let writers: Vec<_> = router
            .list_all()
            .into_iter()
            .filter(|tool| {
                tool.annotations
                    .as_ref()
                    .is_some_and(|hints| hints.read_only_hint == Some(false))
            })
            .map(|tool| tool.name.into_owned())
            .collect();
        assert!(writers.len() >= 4, "the board's tools write: {writers:?}");
        for name in writers {
            assert!(!listed.contains(&name), "{name} writes");
        }
    }

    #[test]
    fn every_tool_declares_whether_it_reads_so_a_new_one_cannot_fall_out() {
        for tool in every_router().list_all() {
            let declared = tool
                .annotations
                .as_ref()
                .and_then(|hints| hints.read_only_hint);
            assert!(declared.is_some(), "{} has no read_only_hint", tool.name);
        }
    }

    #[test]
    fn the_rules_name_the_server_and_each_tool() {
        let rules = allow_rules("codeglance").unwrap();
        assert!(rules.contains(&"mcp(codeglance/review_diff)".to_owned()));
        let other = allow_rules("cg_x-1").unwrap();
        assert!(other.iter().all(|rule| rule.starts_with("mcp(cg_x-1/")));
        assert_eq!(other.len(), rules.len());
    }

    #[test]
    fn a_name_that_could_break_the_json_or_the_rule_is_refused() {
        for bad in ["", "a b", "a\"b", "a/b", "a)b", "é", "a\n"] {
            assert!(allow_rules(bad).is_err(), "{bad:?}");
        }
    }
}
