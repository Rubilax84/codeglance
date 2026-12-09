//! dead_code: the text of `codeglance dead [target]` as a tool. Not always
//! loaded: it is called for a clean-up, not before every Read.

use super::Server;
use super::structure::Elsewhere;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct DeadCodeArgs {
    /// Optional: a project name, alias, directory or file to look in instead of the whole repository.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[tool_router(router = dead_router, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "List definitions nothing seems to use: top-level ones no other file names and their own file only declares, tests, entry files, class and impl members and decorated or attributed definitions left out. Found by name, so approximate: read each before deleting it.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn dead_code(&self, Parameters(args): Parameters<DeadCodeArgs>) -> CallToolResult {
        self.about(&args.at, |tools| tools.dead_code(args.target.as_deref()))
    }
}
