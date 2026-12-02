//! The four tools over MCP on stdio. A failure is a tool error the model
//! reads, never a crash of the server.

use crate::tools::Tools;
use anyhow::Result;
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{
    ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router, transport::stdio,
};
use serde::Deserialize;
use std::sync::Arc;

pub const SERVER_NAME: &str = "codeglance";
const INSTRUCTIONS: &str = "Look at the shape of the code before reading it: list_projects, \
map_project for a project or directory, map_file for one file's symbols with line ranges, \
find_symbol for where something is defined. Then read only the lines you need.";

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MapProjectArgs {
    /// A project name or import alias from list_projects, or a directory or file path relative to the repository root.
    pub target: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MapFileArgs {
    /// A file path relative to the repository root.
    pub path: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FindSymbolArgs {
    /// The symbol's name: exact matches come first, then names starting with it (any case).
    pub name: String,
    /// Optional: a project name, alias or directory to search in instead of the whole repository.
    pub target: Option<String>,
}

#[derive(Clone)]
pub struct Server {
    tools: Arc<Tools>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl Server {
    pub fn new(tools: Tools) -> Self {
        Server {
            tools: Arc::new(tools),
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "List the projects of this repository (from project.json files): name, root directory, tags, import alias. Start here in a monorepo."
    )]
    fn list_projects(&self) -> CallToolResult {
        reply(self.tools.list_projects())
    }

    #[tool(
        description = "Map a project or directory: one line per file with its line count and exported symbols with line ranges. Use it instead of listing and opening files to find where something lives."
    )]
    fn map_project(&self, Parameters(args): Parameters<MapProjectArgs>) -> CallToolResult {
        reply(self.tools.map_project(&args.target))
    }

    #[tool(
        description = "Outline one file: every class, function, type, const and method with its line range. Use it before reading a large file, then read only the line range you need."
    )]
    fn map_file(&self, Parameters(args): Parameters<MapFileArgs>) -> CallToolResult {
        reply(self.tools.map_file(&args.path))
    }

    #[tool(
        description = "Find where a symbol is defined: path:line, kind and the class it is in. Exact name first, then names starting with it. Use it instead of grep for a definition."
    )]
    fn find_symbol(&self, Parameters(args): Parameters<FindSymbolArgs>) -> CallToolResult {
        reply(self.tools.find_symbol(&args.name, args.target.as_deref()))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}

fn reply(answer: Result<String>) -> CallToolResult {
    match answer {
        Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(format!("{error:#}"))]),
    }
}

/// Serves until the client closes stdin.
pub async fn serve(tools: Tools) -> Result<()> {
    let service = Server::new(tools).serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
