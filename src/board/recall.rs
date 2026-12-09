//! Where a reader of the board finds why a seat claimed a file: the
//! conversation of the session named on the line, which envai's recall
//! lists by its id. The board points there only when `envai` is installed,
//! found on `PATH` by looking at the folders, never by running anything.

use crate::program::on_path;
use std::sync::OnceLock;

/// The program recall lives in now.
pub const ENVAI: &str = "envai";
const PATH_ENV: &str = "PATH";
/// The line a board view ends its sessions with.
pub const RECALL_HINT: &str = "Why someone claimed a file: envai recall --session <id>";

/// Whether `envai` is on this process's `PATH`; looked up once.
pub fn envai_on_path() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| on_path(ENVAI, std::env::var_os(PATH_ENV).as_deref()))
}
