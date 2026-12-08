//! The tools over MCP on stdio: the structural ones always,
//! search_code only when a model was found. A failure is a tool error the
//! model reads, never a crash of the server.

mod board;
mod review;

use crate::board::{Board, Callers, Seat, Seats};
use crate::embed::Embedder;
use crate::review::Review;
use crate::roots::Roots;
use crate::search::Search;
use crate::tools::Tools;
use anyhow::{Result, anyhow};
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{
    CacheScope, CallToolResult, ContentBlock, Implementation, ListToolsResult, MetaObject,
    PaginatedRequestParams, ProtocolVersion, ResultType, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

pub const SERVER_NAME: &str = "codeglance";
const INSTRUCTIONS: &str = "Use these tools before Read and grep in Bash: their answers come from \
a cache and cost a small part of the tokens. Before reading a source file longer than about 150 \
lines, call map_file and then Read only the line range you need. To find where a function, \
class, type or constant is defined, call find_symbol instead of grep. To see \
the code of a function, method, class or type you can name, call read_symbol: one call instead \
of find_symbol and then Read (Read the lines before you edit them). To see what a directory or \
project holds, call map_project instead of listing and opening files; list_projects names the \
projects of a monorepo. Use grep in Bash for text and for every place something is used. Every \
tool but the board's and review_diff takes an optional `repo`, the absolute path of another local \
repository, to answer about it instead of this one.";
const SEARCH_INSTRUCTIONS: &str = " When you do not know the name, call search_code with what \
the code does before guessing names with grep.";
const SEARCH_TOOL: &str = "search_code";
/// The `_meta` key Claude Code reads to list a tool in the prompt itself instead of deferring it
/// behind tool search: an agent skips the search step, so a deferred tool is a tool never called.
pub const ALWAYS_LOAD_META: &str = "anthropic/alwaysLoad";

/// The repository a call is about, in every tool that can be asked about another.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct Elsewhere {
    /// Optional: the absolute path of another local repository, or of a folder of them, to answer about instead of this one.
    pub repo: Option<String>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ListProjectsArgs {
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MapProjectArgs {
    /// A project name or import alias from list_projects, or a directory or file path relative to the repository root.
    pub target: String,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MapFileArgs {
    /// A file path relative to the repository root.
    pub path: String,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FindSymbolArgs {
    /// The symbol's name: exact matches come first, then names starting with it (any case).
    pub name: String,
    /// Optional: a project name, alias or directory to search in instead of the whole repository.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadSymbolArgs {
    /// The exact name, or `Class.method` for the method of one class.
    pub name: String,
    /// Optional: a project name, alias or directory to search in instead of the whole repository.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchCodeArgs {
    /// What the code does, in plain words: "where orders are saved", "retry a failed upload".
    pub query: String,
    /// Optional: a project name, alias, directory or file to search in instead of the whole repository.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Clone)]
pub struct Server {
    /// The repository served and the others asked about by path.
    roots: Arc<Roots>,
    /// Whether the served repository can be searched.
    searches: bool,
    /// The seats at the repository's board of the session and of its
    /// subagents; none without a home.
    seats: Option<Arc<Seats>>,
    /// The review of the repository served; none for a folder of them, or
    /// outside every repository.
    review: Option<Arc<Review>>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl Server {
    /// Without `search` the search_code tool is not listed at all, nor
    /// the board's tools without `seats`. review_diff is always listed,
    /// and refuses without `review`.
    pub fn new(roots: Roots, seats: Option<Seats>, review: Option<Review>) -> Self {
        let mut tool_router = Self::tool_router();
        let searches = roots.searches();
        if !searches {
            tool_router.remove_route(SEARCH_TOOL);
        }
        if seats.is_some() {
            tool_router.merge(Self::board_router());
        }
        for route in tool_router.map.values_mut() {
            mark_always_loaded(&mut route.attr);
        }
        tool_router.merge(Self::review_router());
        Server {
            roots: Arc::new(roots),
            searches,
            seats: seats.map(Arc::new),
            review: review.map(Arc::new),
            tool_router,
        }
    }

    #[tool(
        description = "List the projects of this repository (from project.json files): name, root directory, tags, import alias. Start here in a monorepo.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn list_projects(&self, Parameters(args): Parameters<ListProjectsArgs>) -> CallToolResult {
        self.about(&args.at, |tools| tools.list_projects())
    }

    #[tool(
        description = "Map a project or directory: one line per file with its line count and exported symbols with line ranges. Use it instead of listing and opening files to find where something lives.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn map_project(&self, Parameters(args): Parameters<MapProjectArgs>) -> CallToolResult {
        self.about(&args.at, |tools| tools.map_project(&args.target))
    }

    #[tool(
        description = "Outline one file: every class, function, type, const and method with its line range. Use it before reading a large file, then read only the line range you need.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn map_file(&self, Parameters(args): Parameters<MapFileArgs>) -> CallToolResult {
        self.about(&args.at, |tools| tools.map_file(&args.path))
    }

    #[tool(
        description = "Find where a symbol is defined: path:line, kind and the class it is in. Exact name first, then names starting with it. Use it instead of grep for a definition.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn find_symbol(&self, Parameters(args): Parameters<FindSymbolArgs>) -> CallToolResult {
        self.about(&args.at, |tools| {
            tools.find_symbol(&args.name, args.target.as_deref())
        })
    }

    #[tool(
        description = "Read the source of a definition by its exact name (or Class.method): its lines numbered, at most 3 definitions of the name and 120 lines each. Use it instead of find_symbol and then Read when you want to see the code.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn read_symbol(&self, Parameters(args): Parameters<ReadSymbolArgs>) -> CallToolResult {
        self.about(&args.at, |tools| {
            tools.read_symbol(&args.name, args.target.as_deref())
        })
    }

    #[tool(
        description = "Find code by what it does when you do not know its name: the 10 closest functions, methods and classes as path:start-end, kind, name and a similarity score. Then read only those lines.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn search_code(&self, Parameters(args): Parameters<SearchCodeArgs>) -> CallToolResult {
        let chosen = match self.roots.choose(args.at.repo.as_deref()) {
            Ok(chosen) => chosen,
            Err(error) => return reply(Err(error)),
        };
        let Some(search) = chosen.search.clone() else {
            return reply(Err(anyhow!(crate::embed::SETUP)));
        };
        let answer =
            tokio::task::spawn_blocking(move || search.search(&args.query, args.target.as_deref()))
                .await;
        reply(
            chosen
                .named(answer.unwrap_or_else(|_| Err(anyhow!("the search stopped unexpectedly")))),
        )
    }

    /// `ask` of the tools of the repository the call is about.
    fn about(&self, at: &Elsewhere, ask: impl FnOnce(&Tools) -> Result<String>) -> CallToolResult {
        reply(
            self.roots
                .choose(at.repo.as_deref())
                .and_then(|chosen| chosen.named(ask(&chosen.tools))),
        )
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
            .with_instructions(format!(
                "{INSTRUCTIONS}{}{}",
                match self.searches {
                    true => SEARCH_INSTRUCTIONS,
                    false => "",
                },
                match self.seats {
                    Some(_) => board::BOARD_INSTRUCTIONS,
                    None => "",
                }
            ))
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

/// Every tool but review_diff is small and meant to be called before Read and grep, so none of
/// them is worth deferring.
fn mark_always_loaded(tool: &mut Tool) {
    tool.meta
        .get_or_insert_with(MetaObject::new)
        .insert(ALWAYS_LOAD_META.to_owned(), Value::Bool(true));
}

fn reply(answer: Result<String>) -> CallToolResult {
    match answer {
        Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(format!("{error:#}"))]),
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
