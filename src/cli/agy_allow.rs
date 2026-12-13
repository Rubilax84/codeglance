//! `codeglance agy-allow`: the permission rules for the server's read-only
//! tools, and with `--board` the board's, as one JSON array, for a launcher script to paste into agy's
//! settings. It needs no repository: only the tools' own annotations.

use anyhow::Result;
use codeglance::server::{SERVER_NAME, allow_rules};

/// The name the rules are written for when `--server` is not given.
pub const DEFAULT_SERVER: &str = SERVER_NAME;

pub fn print(server: &str, board: bool) -> Result<()> {
    println!("{}", serde_json::to_string(&allow_rules(server, board)?)?);
    Ok(())
}
