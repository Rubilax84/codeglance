//! `codeglance index` as the command line shows it: progress on stderr,
//! a line of totals at the end.

use super::Search;
use anyhow::Result;
use std::io::Write;
use std::time::Instant;

/// Progress on stderr, about a hundred updates whatever the size.
pub fn index_on_stderr(search: &Search, target: Option<&str>) -> Result<String> {
    let started = Instant::now();
    let mut stderr = std::io::stderr();
    let mut progress = |done: usize, total: usize| {
        if done == total || done.is_multiple_of((total / 100).max(1)) {
            let _ = write!(stderr, "\rindexing {done}/{total} files");
            let _ = stderr.flush();
        }
    };
    let report = search.index(target, &mut progress)?;
    eprintln!();
    let reuse = match report.reused_chunks {
        0 => String::new(),
        n => format!(", {n} chunks reused in changed files"),
    };
    Ok(format!(
        "{} files, {} chunks ({} files embedded now{reuse}) in {:.1} s",
        report.files,
        report.chunks,
        report.embedded,
        started.elapsed().as_secs_f64()
    ))
}
