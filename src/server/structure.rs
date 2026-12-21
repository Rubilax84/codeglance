//! The structural tools, over this repository or another asked about by
//! path: list_projects, map_project, map_file, find_symbol, read_symbol,
//! and search_code when a model was found.

use super::names::Lookup;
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
    /// Optional: absolute path of another repository in the served folder. In a folder of repositories a path (`path`, `target`) is enough: it says the repository.
    pub repo: Option<String>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ListProjectsArgs {
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MapProjectArgs {
    /// Show this repository's session history and current changes instead of a map.
    #[serde(default)]
    pub session: bool,
    /// With session=true, remember one short decision for this connection.
    pub decision: Option<String>,
    /// Group files by directory with entry points and likely dependency edges.
    #[serde(default)]
    pub architecture: bool,
    /// Project name or import alias, or a directory or file path from the repository root (in a folder of repositories, absolute or from the folder).
    pub target: String,
    /// Optional: fit the map in about this many tokens, most-used files first.
    pub budget_tokens: Option<usize>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MapFileArgs {
    /// File path from the repository root; in a folder of repositories absolute or from the folder, which says the repository.
    pub path: String,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FindSymbolArgs {
    #[serde(flatten)]
    pub lookup: Lookup,
    /// Optional: project, alias or directory to search in.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadSymbolArgs {
    /// Defaults to session IDs. Pass [] for source or supply previous IDs.
    pub seen: Option<Vec<String>>,
    #[serde(flatten)]
    pub lookup: Lookup,
    /// Optional: project, alias, directory or file to search in.
    pub target: Option<String>,
    #[serde(flatten)]
    pub at: Elsewhere,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchCodeArgs {
    /// Include context plus helper, type and test source excerpts.
    #[serde(default)]
    pub task: bool,
    /// For context, caller depth from 1 to 5 (default 3).
    pub depth: Option<usize>,
    /// Context defaults to session IDs. Pass [] for source or supply previous IDs.
    pub seen: Option<Vec<String>>,
    /// Include the top implementation, dependencies, uses and tests across this repository.
    #[serde(default)]
    pub context: bool,
    /// Describe the behavior in English, e.g. "retry a failed upload". Preserve exact identifiers, paths and literals.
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
        self.about(&args.at, None, |tools| tools.list_projects())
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
        if args.session {
            let answer = self
                .roots
                .choose_one(args.at.repo.as_deref(), Some(&args.target))
                .and_then(|chosen| {
                    chosen.named(
                        chosen
                            .memory
                            .summary(&chosen.tools.scan()?, args.decision.as_deref()),
                    )
                });
            return reply(answer);
        }
        if args.decision.is_some() {
            return reply(Err(anyhow!("set session=true to record a decision")));
        }
        self.about(&args.at, Some(&args.target), |tools| {
            tools.project_view(&args.target, args.budget_tokens, args.architecture)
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
        reply(
            self.roots
                .choose_at(args.at.repo.as_deref(), Some(&args.path))
                .and_then(|chosen| {
                    let text = chosen.named(chosen.tools.map_file(&args.path))?;
                    chosen.memory.record(
                        &text,
                        crate::tools::Delivery {
                            paths: vec![args.path],
                            ..Default::default()
                        },
                    );
                    Ok(text)
                }),
        )
    }

    #[tool(
        description = "Where a name is defined: path:line, kind, class. Exact matches first, then longer names. Pass `names`, several at once. Use instead of grep for a definition.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn find_symbol(&self, Parameters(args): Parameters<FindSymbolArgs>) -> CallToolResult {
        self.about(&args.at, args.target.as_deref(), |tools| {
            tools.find_symbol(args.lookup.asked()?, args.target.as_deref())
        })
    }

    #[tool(
        description = "Source of a definition by name, lines numbered: up to 3 a name, 120 lines each. Pass `names`, several at once. One call instead of find_symbol and Read.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    fn read_symbol(&self, Parameters(args): Parameters<ReadSymbolArgs>) -> CallToolResult {
        let answer = self
            .roots
            .choose_at(args.at.repo.as_deref(), args.target.as_deref())
            .and_then(|chosen| {
                let automatic = args.seen.is_none();
                let seen = args.seen.unwrap_or_else(|| chosen.memory.seen());
                let (answer, issued) = chosen.tools.read_tracking(
                    args.lookup.asked()?,
                    args.target.as_deref(),
                    Some(&seen),
                    automatic,
                )?;
                let text = chosen.named(Ok(answer.text))?;
                chosen.memory.record(&text, issued);
                Ok(text)
            });
        reply(answer)
    }

    #[tool(
        description = "Describe the behavior in English to find code by meaning. Returns up to 10 locations, or 3 with context=true for code and related symbols.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn search_code(&self, Parameters(args): Parameters<SearchCodeArgs>) -> CallToolResult {
        let chosen = match self
            .roots
            .choose_at(args.at.repo.as_deref(), args.target.as_deref())
        {
            Ok(chosen) => chosen,
            Err(error) => return reply(Err(error)),
        };
        let Some(search) = chosen.search.clone() else {
            return reply(Err(anyhow!(crate::embed::SETUP)));
        };
        if chosen.review.is_some() {
            search.watch_edits();
        }
        let memory = chosen.memory.clone();
        let answer = tokio::task::spawn_blocking(move || {
            let mut issued = crate::tools::Delivery {
                task: args.task,
                ..Default::default()
            };
            let result = if args.context || args.task {
                let automatic = args.seen.is_none();
                let seen = args.seen.unwrap_or_else(|| memory.seen());
                let result = search.context_tracking(
                    &args.query,
                    args.target.as_deref(),
                    args.depth.unwrap_or(3),
                    &seen,
                    &mut issued,
                );
                if !automatic {
                    issued.ids.clear();
                }
                result
            } else {
                search.search(&args.query, args.target.as_deref())
            };
            (result, issued)
        })
        .await;
        let (result, issued) = answer.unwrap_or_else(|_| {
            (
                Err(anyhow!("the search stopped unexpectedly")),
                Default::default(),
            )
        });
        let text = chosen.named(result);
        if let Ok(output) = &text {
            chosen.memory.record(output, issued);
        }
        reply(text)
    }

    /// `ask` of the tools of the repository the call is about; `path` is
    /// the file or directory it asks about, which says the repository in
    /// a folder of them (`Roots::choose_at`).
    pub(super) fn about(
        &self,
        at: &Elsewhere,
        path: Option<&str>,
        ask: impl FnOnce(&Tools) -> Result<String>,
    ) -> CallToolResult {
        reply(
            self.roots
                .choose_at(at.repo.as_deref(), path)
                .and_then(|chosen| chosen.named(ask(&chosen.tools))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema_of(args: schemars::Schema) -> serde_json::Value {
        serde_json::to_value(args).unwrap()
    }

    #[test]
    fn the_listed_schema_shows_names_as_an_array_of_strings_and_requires_neither() {
        for schema in [
            schema_of(schemars::schema_for!(ReadSymbolArgs)),
            schema_of(schemars::schema_for!(FindSymbolArgs)),
        ] {
            let names = &schema["properties"]["names"];
            assert_eq!(names["items"]["type"], "string", "{schema}");
            assert!(names["type"].to_string().contains("array"), "{schema}");
            assert!(
                names["description"]
                    .as_str()
                    .unwrap()
                    .contains("[\"parseConfig\", \"Cart.add\"]"),
                "{schema}"
            );
            assert!(
                schema["properties"]["name"]["type"]
                    .to_string()
                    .contains("string")
            );
            assert!(schema.get("required").is_none(), "{schema}");
        }
    }

    #[test]
    fn a_call_with_both_or_neither_says_what_to_give() {
        let read = |args| serde_json::from_value::<ReadSymbolArgs>(args).map(|a| a.lookup.asked());
        assert_eq!(
            read(json!({"names": ["A", "B"]})).unwrap().unwrap(),
            crate::several::Names::whole(["A", "B"])
        );
        assert!(read(json!({"names": ["A"], "name": "B"})).unwrap().is_err());
        assert!(read(json!({})).unwrap().is_err());
    }
}
