//! codeglance: the shape of a repository for an AI coding agent - a map
//! of a project, the outline of a file, where a symbol is defined - so it
//! reads the forty lines it needs instead of the whole file.
//!
//! `repo` knows which files git knows and guards every path; `outline`
//! turns source into symbols; `outlines` and `cache` make that cheap;
//! `grammar` loads, installs and checks the grammars that are not compiled
//! in (C#); `scope` and `nx` turn a target into files; `render` writes text;
//! `body` cuts a definition's source out of its file;
//! `tools` joins them for the CLI and the MCP `server` (`several`
//! answers several names in one call), which
//! answers about the repositories under its own through `roots`. Semantic search:
//! `chunk` cuts files along their outlines, `embed` turns chunks into
//! vectors, `vectors` keeps them by blob id (through `store`, like the
//! outlines), `index` makes or finds a file's vectors, `lexical` counts the words of
//! every chunk, and `search` ranks chunks by both (`eval` measures how well, on a
//! pinned set of questions); `similar` lists the
//! code closest to what a change adds, for a reviewer to catch a second
//! implementation, and `review` where each definition a change touched is
//! used and tested. `transcript` reads a Claude Code session's history,
//! `sessions` finds where sessions keep their files, and `stats` counts
//! how its lookups were made; `hook` answers
//! Claude Code's hooks: the outline instead of a long file read whole
//! and the news of
//! the `board`, which every agent in one repository shares whatever its
//! tool: who is here, what each claimed and the notes they leave; and
//! `git_hook` holds a commit to those claims, as git's pre-commit hook.

/// Shared with the binary so transcript classification can use the same clap schema.
#[doc(hidden)]
#[path = "cli/args.rs"]
pub mod args;
pub mod atomic;
pub mod board;
pub mod body;
pub mod cache;
pub mod cache_dir;
pub mod chunk;
pub mod dead;
pub mod diff;
pub mod doctor;
pub mod download;
pub mod embed;
pub mod eval;
pub mod find;
pub mod fit;
pub mod git_hook;
pub mod grammar;
pub mod hash;
pub mod home;
pub mod hook;
pub mod index;
pub mod jsonc;
pub mod lexical;
pub mod lookup;
pub mod named;
pub mod neighbours;
pub mod nesting;
pub mod nx;
pub mod outline;
pub mod outlines;
pub mod process;
pub mod program;
pub mod ranked;
pub mod regions;
pub mod regular_file;
pub mod render;
pub mod repo;
pub mod review;
pub mod roots;
pub mod scope;
pub mod search;
pub mod server;
pub mod sessions;
pub mod several;
pub mod shell;
pub mod shown;
pub mod shown_path;
pub mod similar;
pub mod stats;
pub mod store;
pub mod tools;
pub mod transcript;
pub(crate) mod turn;
pub mod unsearched;
pub mod vectors;
