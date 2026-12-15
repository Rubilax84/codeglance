//! review_diff: the text of `codeglance review --diff <ref>` as a tool, so
//! the types a change grows are measured in every review an agent makes,
//! not only in those that think of the command. Not always loaded: it is
//! called once a review, not before every Read. It reads the repository
//! the server serves and nothing else; the ref is checked as `--diff`'s is.

use super::{Server, reply};
use crate::repo::ONE_REPOSITORY;
use crate::review::CHAIN_DEPTH;
use crate::roots::Chosen;
use anyhow::anyhow;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReviewDiffArgs {
    /// Git ref to measure from: branch, tag or commit, e.g. origin/dev.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Optional: levels of callers followed for tests, 1 to 3 (default 2).
    pub depth: Option<usize>,
}

#[tool_router(router = review_router, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "Review a change since a git ref: each definition it adds or rewrites with its uses and the tests reaching it (by name, approximate), then each type it grows measured whole. Call before reviewing a branch or a SOLID verdict; read every part it lists.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn review_diff(&self, Parameters(args): Parameters<ReviewDiffArgs>) -> CallToolResult {
        let review = match self.roots.choose(None) {
            Ok(Chosen {
                review: Some(review),
                ..
            }) => review,
            _ => return reply(Err(anyhow!(ONE_REPOSITORY))),
        };
        let depth = args.depth.unwrap_or(CHAIN_DEPTH);
        let answer =
            tokio::task::spawn_blocking(move || review.review_at(&args.reference, depth)).await;
        reply(answer.unwrap_or_else(|_| Err(anyhow!("the review stopped unexpectedly"))))
    }
}
