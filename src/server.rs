//! The tools over MCP on stdio: the structural ones always,
//! search_code only when a model was found. A failure is a tool error the
//! model reads, never a crash of the server.

mod allow;
mod arguments;
mod board;
mod dead;
pub(crate) mod memory;
mod names;
mod review;
mod schema;
mod structure;
mod uses;

use crate::board::{Board, Callers, Seat, Seats};
use crate::embed::Embedder;
use crate::fit::fit;
use crate::review::Review;
use crate::roots::Roots;
use crate::search::Search;
use crate::tools::Tools;
use anyhow::Result;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
    Implementation, ListToolsResult, MetaObject, PaginatedRequestParams, ProtocolVersion,
    ResultType, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt, tool_handler, transport::stdio};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

pub use allow::{allow_rules, board_tools, read_only_tools};

pub const SERVER_NAME: &str = "codeglance";
const INSTRUCTIONS: &str = "Prefer these tools to Read and grep in Bash: they answer from a cache \
for a fraction of the tokens. Before reading a source file over about 400 lines, call map_file, \
then Read only the range you need. Find a definition with find_symbol, not grep; see its code \
with read_symbol, `names: [..]` several in one call (Read the lines before editing them). See what a directory holds with \
map_project; list_projects names a monorepo's projects. find_uses lists who uses a \
definition and the tests naming it. Set impact=true before editing. Unchanged means already returned here. Pass seen: [] for fresh source. Use grep in Bash for text. Most tools take `repo`, to ask about another repository in this folder; in a folder of repositories a path (`path`, `target`) is enough.";
const SEARCH_INSTRUCTIONS: &str = " When the name is unknown, use search_code before guessing names with grep. \
Describe the behavior in English, translating the request if needed. Keep identifiers, paths and literals exact. \
Reply in the user's language. For implementation work, set context=true to include dependencies, uses and tests.";
/// One line a tool, with what it takes: for a client whose tools load
/// lazily (Antigravity), where an agent its own instructions send to `rg`
/// does not look the tools up before the first call.
const CHEAT_SHEET: &str = " Callable by name before they load: map_file {path}, find_symbol \
{names}, read_symbol {names, e.g. [\"parseConfig\", \"Cart.add\"]}.";
const SEARCH_CHEAT_SHEET: &str = " search_code {query}.";
const SEARCH_TOOL: &str = "search_code";
/// The `_meta` key Claude Code reads to list a tool in the prompt itself instead of deferring it
/// behind tool search: an agent skips the search step, so a deferred tool is a tool never called.
pub const ALWAYS_LOAD_META: &str = "anthropic/alwaysLoad";
/// The tools meant to be called before Read and grep, listed up front. The
/// rest (the board's, list_projects, review_diff, find_uses, dead_code) are called
/// once a task or less: deferred, they cost a tool search when used
/// instead of their schemas in every request, and the instructions name
/// them so that search finds them.
const ALWAYS_LOADED: [&str; 5] = [
    "map_file",
    "find_symbol",
    "read_symbol",
    "map_project",
    SEARCH_TOOL,
];

#[derive(Clone)]
pub struct Server {
    /// The repository served and the others asked about by path.
    roots: Arc<Roots>,
    /// Whether the served repository can be searched.
    searches: bool,
    /// The seats at the repository's board of the session and of its
    /// subagents; none without a home.
    seats: Option<Arc<Seats>>,
    tool_router: ToolRouter<Self>,
}

impl Server {
    /// Without `search` the search_code tool is not listed at all, nor
    /// the board's tools without `seats`. review_diff and dead_code are
    /// always listed; review_diff and find_uses refuse without a review.
    pub fn new(roots: Roots, seats: Option<Seats>, review: Option<Review>) -> Self {
        let roots = roots.reviewing(review);
        let mut tool_router = Self::structure_router();
        let searches = roots.searches();
        if !searches {
            tool_router.remove_route(SEARCH_TOOL);
        }
        if seats.is_some() {
            tool_router.merge(Self::board_router());
        }
        if roots.has_root() {
            for name in ALWAYS_LOADED {
                if let Some(route) = tool_router.map.get_mut(name) {
                    mark_always_loaded(&mut route.attr);
                }
            }
        }
        tool_router.merge(Self::review_router());
        tool_router.merge(Self::uses_router());
        tool_router.merge(Self::dead_router());
        schema::slim_router(&mut tool_router);
        Server {
            roots: Arc::new(roots),
            searches,
            seats: seats.map(Arc::new),
            tool_router,
        }
    }
}

/// What the server tells the agent: the rules, search's when the
/// repository can be searched, the cheat sheet, the board's with a board.
fn instructions(searches: bool, board: bool) -> String {
    let (search, search_sheet) = match searches {
        true => (SEARCH_INSTRUCTIONS, SEARCH_CHEAT_SHEET),
        false => ("", ""),
    };
    let board = match board {
        true => board::BOARD_INSTRUCTIONS,
        false => "",
    };
    format!("{INSTRUCTIONS}{search}{CHEAT_SHEET}{search_sheet}{board}")
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
            .with_instructions(if self.roots.has_root() {
                instructions(self.searches, self.seats.is_some())
            } else {
                "This MCP server has no repository. For a known project use the CLI in its folder: `codeglance read NAME`, `codeglance uses NAME`, or `codeglance search QUERY`. Write semantic queries in English. Keep identifiers, paths and literals exact. Reply in the user's language. From another directory use `codeglance --repo DIR find NAME`. Start the session inside the project to enable MCP navigation.".to_owned()
            })
    }

    /// The tool router's call; an argument that does not fit is answered
    /// with the arguments the tool takes (`arguments`).
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.clone();
        if let Some(seats) = &self.seats {
            seats.main().called(crate::board::now());
        }
        let tcc = ToolCallContext::new(self, request, context);
        let response = self.tool_router.call(tcc).await?;
        Ok(arguments::explained(response, self.tool_router.get(&name)))
    }

    /// The tool router's own listing, after the session's seat is taken:
    /// from protocol 2026-07-28 on there is no `initialize`, and this is the
    /// first request a client makes that says who it is.
    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.sit(&context.meta);
        let cache_hints = context
            .protocol_version()
            .is_some_and(|version| version >= ProtocolVersion::V_2026_07_28);
        Ok(ListToolsResult {
            result_type: Some(ResultType::COMPLETE),
            tools: self.tool_router.list_all(),
            meta: None,
            next_cursor: None,
            ttl_ms: cache_hints.then_some(0),
            cache_scope: cache_hints.then_some(CacheScope::Public),
        })
    }
}

/// Lists `tool` in the prompt itself instead of behind tool search.
fn mark_always_loaded(tool: &mut Tool) {
    tool.meta
        .get_or_insert_with(MetaObject::new)
        .insert(ALWAYS_LOAD_META.to_owned(), Value::Bool(true));
}

fn reply(answer: Result<String>) -> CallToolResult {
    match answer {
        Ok(text) => CallToolResult::success(vec![ContentBlock::text(fit(&text))]),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(fit(&format!("{error:#}")))]),
    }
}

/// Serves until the client closes stdin. The seat at the board of `root`
/// is named after the client once it has said who it is, and leaves the
/// board when the server ends; without a root there is no board to sit at.
pub async fn serve(
    tools: Tools,
    search: Option<Search>,
    embedder: Option<Arc<dyn Embedder>>,
    root: Option<&Path>,
    review: Option<Review>,
) -> Result<()> {
    let seats = root.zip(Board::boards_dir()).map(|(root, boards)| {
        let board = Board::new(&boards, root);
        let callers = Callers::of(&board);
        Seats::new(
            Seat::served(board, root.to_path_buf(), std::process::id()),
            callers,
        )
    });
    let server = Server::new(Roots::new(root, tools, search, embedder), seats, review);
    let seats = server.seats.clone();
    let service = server.serve(stdio()).await?;
    // A client that said who it is in `initialize` sits now; one on a later
    // protocol at its first request (`Server::sit`).
    if let (Some(seats), Some(info)) = (seats, service.peer().peer_info()) {
        // A board that cannot be written leaves the other tools working.
        let _ = seats
            .main()
            .sit(&info.client_info.name, crate::board::now());
    }
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(result: &CallToolResult) -> &str {
        &result.content[0].as_text().unwrap().text
    }

    #[test]
    fn an_answer_and_an_error_are_fitted_alike() {
        let long = "x".repeat(crate::fit::MAX_LINE_CHARS + 5);
        let fitted = crate::fit::fit(&long);
        assert!(fitted.ends_with(" … 5 more"), "{fitted}");
        let answer = reply(Ok(long.clone()));
        assert_eq!(
            (answer.is_error, text(&answer)),
            (Some(false), fitted.as_str())
        );
        let error = reply(Err(anyhow::anyhow!(long)));
        assert_eq!(
            (error.is_error, text(&error)),
            (Some(true), fitted.as_str())
        );
    }

    #[test]
    fn the_cheat_sheet_names_what_each_tool_takes_and_search_only_when_it_runs() {
        let with_search = instructions(true, false);
        for line in [
            "map_file {path}",
            "find_symbol {names}",
            "read_symbol {names, e.g. [\"parseConfig\", \"Cart.add\"]}",
            "search_code {query",
        ] {
            assert!(with_search.contains(line), "{line}: {with_search}");
        }
        let without = instructions(false, false);
        assert!(without.contains("read_symbol {names"), "{without}");
        assert!(!without.contains("search_code"), "{without}");
        assert!(!without.contains(board::BOARD_INSTRUCTIONS.trim()));
        assert!(instructions(false, true).ends_with(board::BOARD_INSTRUCTIONS));
        assert!(with_search.starts_with(INSTRUCTIONS));
    }

    #[test]
    fn instructions_name_grep_in_bash_not_a_grep_tool() {
        assert!(!INSTRUCTIONS.contains("Grep"), "{INSTRUCTIONS}");
        assert!(
            !SEARCH_INSTRUCTIONS.contains("Grep"),
            "{SEARCH_INSTRUCTIONS}"
        );
        assert!(INSTRUCTIONS.contains("grep in Bash"), "{INSTRUCTIONS}");
        assert!(
            SEARCH_INSTRUCTIONS.contains("grep"),
            "{SEARCH_INSTRUCTIONS}"
        );
    }
}
