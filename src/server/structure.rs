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
    /// Optional: the absolute path of a repository at or under the folder this server serves, to answer about instead of the whole of it.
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
    /// Optional: fit the map in about this many tokens, the files and definitions other files name most first and the rest counted.
    pub budget_tokens: Option<usize>,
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
    /// Optional: a project name, alias, directory or file to search in instead of the whole repository.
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

#[tool_router(router = structure_router, vis = "pub(super)")]
impl Server {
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
        description = "Map a project or directory: one line per file with its line count and exported symbols with line ranges. Use it instead of listing and opening files to find where something lives. With budget_tokens, a large project fits: the most referenced files and definitions first.",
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
