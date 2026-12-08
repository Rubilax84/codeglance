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

/// What a program that ran to its end printed, and whether it succeeded.
pub struct Ended {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// `command` run to its end within `limit`, its stderr kept: for a caller
/// that tells why it failed in the program's own words (git's). `Err` only
/// when it could not start, its output could not be read, or it was killed
/// for taking longer.
pub fn run_to_end(command: Command, limit: Duration) -> Result<Ended, Failure> {
    finish(command, None, limit, Stdio::piped())
}

fn run_fed(command: Command, input: Option<Vec<u8>>, limit: Duration) -> Result<String, Failure> {
    let ended = finish(command, input, limit, Stdio::null())?;
    if ended.success {
        Ok(String::from_utf8_lossy(&ended.stdout).into_owned())
    } else {
        Err(Failure::Failed)
    }
}

/// `command` given `input`, waited for up to `limit`; its stderr goes to
/// `stderr`, and is read only when that is a pipe.
fn finish(
    mut command: Command,
    input: Option<Vec<u8>>,
    limit: Duration,
    stderr: Stdio,
) -> Result<Ended, Failure> {
    let stdin = match input {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    };
    let mut child = command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(stderr)
        .spawn()
        .map_err(|_| Failure::NotStarted)?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // Written beside the reading, so neither pipe fills and stalls the
        // other; a program that stops reading ends the write with its exit.
        thread::spawn(move || stdin.write_all(&input));
    }
    let stdout = read_beside(child.stdout.take().ok_or(Failure::NotStarted)?);
    let stderr = child.stderr.take().map(read_beside);
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
            // The readers are left: a child of the program may hold the pipes.
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failure::TimedOut);
            }
        }
    };
    let stdout = collected(&stdout, deadline)?;
    let stderr = match stderr {
        Some(stderr) => collected(&stderr, deadline)?,
        None => Vec::new(),
    };
    Ok(Ended {
        success: status.success(),
        stdout,
        stderr,
    })
}

/// A pipe read to its end on a thread of its own, so a long output never
/// fills it and stalls the program.
fn read_beside(mut pipe: impl Read + Send + 'static) -> mpsc::Receiver<Option<Vec<u8>>> {
    let (send, read) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = send.send(pipe.read_to_end(&mut bytes).ok().map(|_| bytes));
    });
    read
}

/// What `read_beside` read. A child of the program may hold the pipe past
/// its exit: the end is waited for up to the same deadline, the reader left.
fn collected(
    read: &mpsc::Receiver<Option<Vec<u8>>>,
    deadline: Instant,
) -> Result<Vec<u8>, Failure> {
    let left = deadline.saturating_duration_since(Instant::now());
    match read.recv_timeout(left) {
        Ok(bytes) => bytes.ok_or(Failure::Failed),
        Err(_) => Err(Failure::TimedOut),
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

    #[test]
    fn a_run_to_its_end_keeps_both_outputs_and_still_has_an_end() {
        let mut sh = Command::new("sh");
        sh.args(["-c", "echo out; echo err >&2; exit 3"]);
        let ended = run_to_end(sh, Duration::from_secs(5)).unwrap_or_else(|_| panic!("ran"));
        assert!(!ended.success);
        assert_eq!(ended.stdout, b"out\n");
        assert_eq!(ended.stderr, b"err\n");
        let mut slow = Command::new("sh");
        slow.args(["-c", "sleep 3"]);
        let stopped = run_to_end(slow, Duration::from_millis(100));
        assert!(matches!(stopped, Err(Failure::TimedOut)));
        let held = {
            let mut sh = Command::new("sh");
            sh.args(["-c", "(sleep 3 >/dev/null &); echo hi"]);
            run_to_end(sh, Duration::from_millis(300))
        };
        assert!(matches!(held, Err(Failure::TimedOut)), "stderr held open");
    }
}
