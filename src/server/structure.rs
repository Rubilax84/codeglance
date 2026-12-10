//! The structural tools, over this repository or another asked about by
//! path: list_projects, map_project, map_file, find_symbol, read_symbol,
//! and search_code when a model was found.

use super::{Server, reply};
use crate::tools::Tools;
use anyhow::{Result, anyhow};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;

/// The repository a call is about, in every tool that can be asked about another.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct Elsewhere {
    /// Optional: absolute path of another repository in the served folder.
    pub repo: Option<String>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ListProjectsArgs {
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MapProjectArgs {
    /// Project name or import alias, or a directory or file path from the repository root.
    pub target: String,
    /// Optional: fit the map in about this many tokens, most-used files first.
    pub budget_tokens: Option<usize>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MapFileArgs {
    /// File path from the repository root.
    pub path: String,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FindSymbolArgs {
    /// The name (any case).
    pub name: String,
    /// Optional: project, alias or directory to search in.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadSymbolArgs {
    /// Exact name, or `Class.method`.
    pub name: String,
    /// Optional: project, alias, directory or file to search in.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchCodeArgs {
    /// What the code does, in plain words: "retry a failed upload".
    pub query: String,
    /// Optional: project, alias, directory or file to search in.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[tool_router(router = structure_router, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "List the monorepo's projects (project.json): name, root, tags, import alias.",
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
        description = "Map a project or directory: each file's line count and exported symbols with line ranges. Use instead of listing and opening files.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn map_project(&self, Parameters(args): Parameters<MapProjectArgs>) -> CallToolResult {
        self.about(&args.at, |tools| {
            tools.map_project(&args.target, args.budget_tokens)
        })
    }

    #[tool(
        description = "Outline a file: each definition with its line range. Use before reading a long file, then read only the range you need.",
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
        description = "Where a name is defined: path:line, kind, class. Exact matches first, then longer names. Use instead of grep for a definition.",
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
        description = "Source of a definition by name, lines numbered: up to 3 definitions, 120 lines each. One call instead of find_symbol and Read.",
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
        description = "Find code by what it does, name unknown: the 10 closest functions and classes as path:start-end with a score.",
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
    pub(super) fn about(
        &self,
        at: &Elsewhere,
        ask: impl FnOnce(&Tools) -> Result<String>,
    ) -> CallToolResult {
        reply(
            self.roots
                .choose(at.repo.as_deref())
                .and_then(|chosen| chosen.named(ask(&chosen.tools))),
        )
    }
}
