//! Running a program the guard needs an answer of: argv only, no shell, no
//! input, and an end to its waiting.

use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How often a running program is asked whether it is done.
const POLL: Duration = Duration::from_millis(5);
/// Git is told not to write to the repository (the index refresh).
const NO_OPTIONAL_LOCKS: (&str, &str) = ("GIT_OPTIONAL_LOCKS", "0");

/// Why a program gave no output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// It could not be started: not installed, or not executable.
    NotStarted,
    /// It exited with a non-zero status.
    Failed,
    /// It ran past the limit and was killed.
    TimedOut,
}

/// What `program` prints on stdout when it succeeds within `limit`; `None`
/// when it cannot start, fails, or is killed for taking longer.
pub fn output(program: &OsStr, args: &[String], dir: &Path, limit: Duration) -> Option<String> {
    run(program, args, dir, limit).ok()
}

/// `output`, saying why there was none. Stderr is dropped, never read.
pub fn run(
    program: &OsStr,
    args: &[String],
    dir: &Path,
    limit: Duration,
) -> Result<String, Failure> {
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env(NO_OPTIONAL_LOCKS.0, NO_OPTIONAL_LOCKS.1)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Failure::NotStarted)?;
    let mut stdout = child.stdout.take().ok_or(Failure::NotStarted)?;
    // Read as it runs, so a long output never fills the pipe and stalls it.
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).ok().map(|_| bytes)
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
            // The reader is left: a child of the program may hold the pipe.
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failure::TimedOut);
            }
        }
    };
    let bytes = reader.join().ok().flatten().ok_or(Failure::Failed)?;
    if status.success() {
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        Err(Failure::Failed)
    }
}
