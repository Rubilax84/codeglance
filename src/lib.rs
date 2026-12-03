//! codeglance: the shape of a repository for an AI coding agent - a map
//! of a project, the outline of a file, where a symbol is defined - so it
//! reads the forty lines it needs instead of the whole file.
//!
//! `repo` knows which files git knows and guards every path; `outline`
//! turns source into symbols; `outlines` and `cache` make that cheap;
//! `scope` and `nx` turn a target into files; `render` writes text;
//! `tools` joins them for the CLI and the MCP `server`. Semantic search:
//! `chunk` cuts files along their outlines, `embed` turns chunks into
//! vectors, `vectors` keeps them by blob id (through `store`, like the
//! outlines), `index` makes or finds a file's vectors, `lexical` counts the words of
//! every chunk, and `search` ranks chunks by both; `similar` lists the
//! code closest to what a change adds, for a reviewer to catch a second
//! implementation. `hook` is a Claude Code hook that sends an agent to
//! the outline instead of reading a long file whole.

pub mod cache;
pub mod chunk;
pub mod embed;
pub mod find;
pub mod hash;
pub mod hook;
pub mod index;
pub mod jsonc;
pub mod lexical;
pub mod nx;
pub mod outline;
pub mod outlines;
pub mod render;
pub mod repo;
pub mod scope;
pub mod search;
pub mod server;
pub mod similar;
pub mod store;
pub mod tools;
pub mod vectors;
