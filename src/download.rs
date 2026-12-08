//! A file fetched over HTTPS by the system's own `curl`, so the crate takes
//! no HTTP dependency: the model and the grammars come down the same way.
//! Whoever calls it checks what arrived against a pinned checksum.

use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

/// `url` into `to`, following redirects to HTTPS only; an HTTP error
/// status fails it. The addresses are compiled in (a test serves a
/// `file://` one), so only where a redirect leads is limited here.
pub fn download(url: &str, to: &Path, what: &str) -> Result<()> {
    run(
        Command::new("curl")
            .args(["--fail", "--location", "--proto-redir", "=https"])
            .args(["--progress-bar", "--output"])
            .arg(to)
            .arg(url),
        what,
    )
}

/// `command` run to its end; a start or an exit that failed names `what`.
pub fn run(command: &mut Command, what: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("cannot {what}: {:?} did not start", command.get_program()))?;
    if !status.success() {
        bail!(
            "cannot {what}: {:?} exited with {status}",
            command.get_program()
        );
    }
    Ok(())
}
