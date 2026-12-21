//! find_uses: the text of `codeglance uses <name>` as a tool, so an agent
//! about to change a definition sees what uses it, not only a review of a
//! change already made. Not always loaded: it is called before an edit,
//! not before every Read.

use super::Server;
use super::names::Lookup;
use super::reply;
use super::structure::Elsewhere;
use crate::repo::ONE_REPOSITORY;
use crate::review::USES_DEPTH;
use anyhow::anyhow;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FindUsesArgs {
    /// Preview affected files and prioritized tests before editing. Defaults to depth 3.
    #[serde(default)]
    pub impact: bool,
    #[serde(flatten)]
    pub lookup: Lookup,
    /// Optional: levels of callers followed, 1 to 5 (default 1).
    pub depth: Option<usize>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[tool_router(router = uses_router, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "Who uses definitions, `names` several at once: where each is used, its callers up to 5 levels and the tests that name it. Found by name, so a common name gathers other types' calls. Call before changing one.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn find_uses(&self, Parameters(args): Parameters<FindUsesArgs>) -> CallToolResult {
        let chosen = match self.roots.choose_one(args.at.repo.as_deref(), None) {
            Ok(chosen) => chosen,
            Err(error) => return reply(Err(error)),
        };
        let Some(review) = chosen.review.clone() else {
            return reply(Err(anyhow!(ONE_REPOSITORY)));
        };
        let asked = match args.lookup.asked() {
            Ok(asked) => asked,
            Err(error) => return reply(Err(error)),
        };
        let depth = args
            .depth
            .unwrap_or(if args.impact { 3 } else { USES_DEPTH });
        let answer = tokio::task::spawn_blocking(move || {
            if args.impact {
                review.impact_of(asked, depth, false)
            } else {
                review.uses_of(asked, depth)
            }
        })
        .await;
        reply(
            chosen.named(
                answer
                    .unwrap_or_else(|_| Err(anyhow!("the lookup stopped unexpectedly")))
                    .map(|answered| answered.text),
            ),
        )
    }
}
