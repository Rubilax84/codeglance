//! review_diff: the text of `codeglance review --diff <ref>` as a tool, so
//! the types a change grows are measured in every review an agent makes,
//! not only in those that think of the command. Not always loaded: it is
//! called once a review, not before every Read. It reads the repository
//! the server serves and nothing else; the ref is checked as `--diff`'s is.

use super::{Server, reply};
use crate::repo::ONE_REPOSITORY;
use crate::review::CHAIN_DEPTH;
use anyhow::anyhow;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReviewDiffArgs {
    /// The git ref the change is measured from: a branch, a tag or a commit, such as origin/dev.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Optional: how many levels of callers to follow by name for the tests that reach each definition, 1 to 3 (default 2; 1 is direct uses only).
    pub depth: Option<usize>,
}

#[tool_router(router = review_router, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "Review a change since a git ref: for each definition it adds or rewrites, where it is used and which tests name it, and (by name, approximate) the callers of its callers and the tests reached through them; then each type it grows measured whole (fields, deps, methods, every file it spans), asked whether it still does one job past the limits. Call it before reviewing a branch or giving a SOLID verdict, then read every part it lists.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn review_diff(&self, Parameters(args): Parameters<ReviewDiffArgs>) -> CallToolResult {
        let Some(review) = self.review.clone() else {
            return reply(Err(anyhow!(ONE_REPOSITORY)));
        };
        let depth = args.depth.unwrap_or(CHAIN_DEPTH);
        let answer =
            tokio::task::spawn_blocking(move || review.review_at(&args.reference, depth)).await;
        reply(answer.unwrap_or_else(|_| Err(anyhow!("the review stopped unexpectedly"))))
    }
}
