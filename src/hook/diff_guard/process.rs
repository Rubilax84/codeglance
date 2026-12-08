//! Running a program the guard needs an answer of: argv only, no shell, no
//! input, and an end to its waiting.

use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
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
    let (send, read) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = send.send(stdout.read_to_end(&mut bytes).ok().map(|_| bytes));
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
    // A child of the program may hold the pipe past its exit: the end of
    // the output is waited for up to the same deadline, the reader left.
    let left = deadline.saturating_duration_since(Instant::now());
    let bytes = match read.recv_timeout(left) {
        Ok(bytes) => bytes.ok_or(Failure::Failed)?,
        Err(_) => return Err(Failure::TimedOut),
    };
    if status.success() {
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        Err(Failure::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str, limit: Duration) -> Result<String, Failure> {
        let args = ["-c".to_owned(), script.to_owned()];
        run(OsStr::new("sh"), &args, Path::new("."), limit)
    }

    #[test]
    fn a_child_holding_the_output_past_the_exit_is_timed_out_at_the_limit() {
        let started = Instant::now();
        let held = sh("(sleep 3 &); echo hi", Duration::from_millis(300));
        assert_eq!(held, Err(Failure::TimedOut));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn an_output_a_failure_and_a_slow_program_each_get_their_answer() {
        let limit = Duration::from_secs(5);
        assert_eq!(sh("echo hi", limit), Ok("hi\n".to_owned()));
        assert_eq!(sh("echo hi; exit 1", limit), Err(Failure::Failed));
        assert_eq!(
            sh("sleep 3", Duration::from_millis(100)),
            Err(Failure::TimedOut)
        );
        let missing = run(OsStr::new("/nonexistent/x"), &[], Path::new("."), limit);
        assert_eq!(missing, Err(Failure::NotStarted));
    }
}
