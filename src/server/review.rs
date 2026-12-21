//! review_diff: the text of `codeglance review --diff <ref>` as a tool, so
//! the types a change grows are measured in every review an agent makes,
//! not only in those that think of the command. Not always loaded: it is
//! called once a review, not before every Read. It reads the repository
//! the server serves, or the one `repo` or `path` names under its folder; the ref
//! is checked as `--diff`'s is.

use super::structure::Elsewhere;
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
    /// Check untouched caller sites, implementations and linked tests.
    #[serde(default)]
    pub completeness: bool,
    /// Git ref to measure from: branch, tag or commit, e.g. origin/dev.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Optional: levels of callers followed for tests, 1 to 5 (default 2).
    pub depth: Option<usize>,
    /// Prioritize suggested test files and explain each path through callers.
    pub impact: Option<bool>,
    /// Optional: a file or directory of the repository to review; in a folder of repositories it says which.
    pub path: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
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
        let chosen = match self
            .roots
            .choose_one(args.at.repo.as_deref(), args.path.as_deref())
        {
            Ok(chosen) => chosen,
            Err(error) => return reply(Err(error)),
        };
        let Some(review) = chosen.review.clone() else {
            return reply(Err(anyhow!(ONE_REPOSITORY)));
        };
        let depth = args.depth.unwrap_or(CHAIN_DEPTH);
        let answer = tokio::task::spawn_blocking(move || {
            if args.completeness {
                anyhow::ensure!(
                    !args.impact.unwrap_or(false),
                    "choose completeness or impact"
                );
                review
                    .completeness(&args.reference, depth, false)
                    .map(|v| v.text)
            } else if args.impact.unwrap_or(false) {
                review.impact(&args.reference, depth, false).map(|v| v.text)
            } else {
                review.review_at(&args.reference, depth)
            }
        })
        .await;
        reply(
            chosen
                .named(answer.unwrap_or_else(|_| Err(anyhow!("the review stopped unexpectedly")))),
        )
    }
}
