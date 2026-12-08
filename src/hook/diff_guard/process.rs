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

/// What `program` prints on stdout when it succeeds within `limit`; `None`
/// when it cannot start, fails, or is killed for taking longer.
pub fn output(program: &OsStr, args: &[String], dir: &Path, limit: Duration) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env(NO_OPTIONAL_LOCKS.0, NO_OPTIONAL_LOCKS.1)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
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
                return None;
            }
        }
    };
    let bytes = reader.join().ok()??;
    status
        .success()
        .then(|| String::from_utf8_lossy(&bytes).into_owned())
}
