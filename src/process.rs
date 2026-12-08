//! Running a program a hook or a review needs an answer of: argv only, no
//! shell, no input, and an end to its waiting.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// How often a running program is asked whether it is done.
const POLL: Duration = Duration::from_millis(5);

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

/// What `command` prints on stdout when it succeeds within `limit`; `None`
/// when it cannot start, fails, or is killed for taking longer.
pub fn output(command: Command, limit: Duration) -> Option<String> {
    run(command, limit).ok()
}

/// `output` of `command` given `input` on stdin, written as it runs.
pub fn output_fed(command: Command, input: Vec<u8>, limit: Duration) -> Option<String> {
    run_fed(command, Some(input), limit).ok()
}

/// `output`, saying why there was none. Stderr is dropped, never read.
pub fn run(command: Command, limit: Duration) -> Result<String, Failure> {
    run_fed(command, None, limit)
}

fn run_fed(
    mut command: Command,
    input: Option<Vec<u8>>,
    limit: Duration,
) -> Result<String, Failure> {
    let stdin = match input {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    };
    let mut child = command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Failure::NotStarted)?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // Written beside the reading, so neither pipe fills and stalls the
        // other; a program that stops reading ends the write with its exit.
        thread::spawn(move || stdin.write_all(&input));
    }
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
        let mut sh = Command::new("sh");
        sh.args(["-c", script]);
        run(sh, limit)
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
        let missing = run(Command::new("/nonexistent/x"), limit);
        assert_eq!(missing, Err(Failure::NotStarted));
    }

    #[test]
    fn the_input_reaches_the_program_and_a_large_one_never_stalls_it() {
        let limit = Duration::from_secs(5);
        let cat = || Command::new("cat");
        assert_eq!(
            output_fed(cat(), b"a\0b".to_vec(), limit),
            Some("a\0b".to_owned())
        );
        let large = vec![b'x'; 1 << 20];
        let echoed = output_fed(cat(), large.clone(), limit).unwrap();
        assert_eq!(echoed.len(), large.len());
        let mut head = Command::new("head");
        head.args(["-c", "1"]);
        assert_eq!(output_fed(head, large, limit), Some("x".to_owned()));
    }
}
