//! codeglance: the shape of a repository for an AI coding agent - a map
//! of a project, the outline of a file, where a symbol is defined - so it
//! reads the forty lines it needs instead of the whole file.
//!
//! `repo` knows which files git knows and guards every path; `outline`
//! turns source into symbols; `outlines` and `cache` make that cheap;
//! `scope` and `nx` turn a target into files; `render` writes text;
//! `tools` joins them for the CLI and the MCP `server`.

pub mod cache;
pub mod find;
pub mod hash;
pub mod jsonc;
pub mod nx;
pub mod outline;
pub mod outlines;
pub mod render;
pub mod repo;
pub mod scope;
pub mod server;
pub mod tools;
