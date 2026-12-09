//! `codeglance recall`, which the 0.3 releases had, moved to envai: the
//! command stays, hidden, so the instructions and habits that still call
//! it reach `envai recall`. The arguments go to envai as they were given,
//! never through a shell; the options envai does not take are dropped and
//! named.

use anyhow::{Context, Result};
use codeglance::board::{ENVAI, envai_on_path};
use std::ffi::{OsStr, OsString};
use std::process::Command;

/// Where envai is, as the README links it.
const ENVAI_URL: &str = "https://gitlab.com/dryaglin.andrei/envai";
/// The exit status when envai is not installed: the call could not run.
const MISSING_STATUS: i32 = 2;
/// Options of the old recall that take a value and that envai lacks.
const DROPPED: &[&str] = &["--sessions", "--transcript"];

/// Runs `envai recall <args>` in place of this process; without envai on
/// `PATH`, says where recall lives now and exits with `MISSING_STATUS`.
pub fn forward(args: &[OsString]) -> Result<()> {
    let (kept, dropped) = split(args);
    let shown = shown(&kept);
    if !envai_on_path() {
        eprintln!(
            "codeglance recall moved to envai ({ENVAI_URL}): install it and run `{ENVAI} recall{shown}`"
        );
        std::process::exit(MISSING_STATUS);
    }
    let dropped = match dropped.is_empty() {
        true => String::new(),
        false => format!(
            " (dropped, envai does not take them: {})",
            dropped.join(" ")
        ),
    };
    eprintln!("codeglance recall moved to envai; running: {ENVAI} recall{shown}{dropped}");
    let mut envai = Command::new(ENVAI);
    envai.arg("recall").args(&kept);
    run(envai)
}

/// The process replaced by `envai`: its output and exit status are envai's.
#[cfg(unix)]
fn run(mut envai: Command) -> Result<()> {
    use std::os::unix::process::CommandExt;
    Err(envai.exec()).context("running envai")
}

#[cfg(not(unix))]
fn run(mut envai: Command) -> Result<()> {
    let status = envai.status().context("running envai")?;
    std::process::exit(status.code().unwrap_or(1));
}

/// The arguments envai takes, and the dropped ones as given (each option
/// with its value), in order.
fn split(args: &[OsString]) -> (Vec<OsString>, Vec<String>) {
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        let name = text.split('=').next().unwrap_or(&text);
        if !DROPPED.contains(&name) {
            kept.push(arg.clone());
            continue;
        }
        let mut gone = text.into_owned();
        if !gone.contains('=')
            && let Some(value) = args.next()
        {
            gone = format!("{gone} {}", value.to_string_lossy());
        }
        dropped.push(gone);
    }
    (kept, dropped)
}

/// `args` as the line names them, each after a space; for reading only.
fn shown(args: &[OsString]) -> String {
    args.iter()
        .map(|arg| format!(" {}", OsStr::to_string_lossy(arg)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split_of(args: &[&str]) -> (Vec<String>, Vec<String>) {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let (kept, dropped) = split(&args);
        let kept = kept
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        (kept, dropped)
    }

    #[test]
    fn the_old_options_are_dropped_with_their_values() {
        let (kept, dropped) = split_of(&[
            "auth bug",
            "--sessions",
            "30",
            "--show",
            "2",
            "--transcript=/t/a.jsonl",
            "--transcript",
            "/t/b.jsonl",
        ]);
        assert_eq!(kept, ["auth bug", "--show", "2"]);
        assert_eq!(
            dropped,
            [
                "--sessions 30",
                "--transcript=/t/a.jsonl",
                "--transcript /t/b.jsonl"
            ]
        );
    }

    #[test]
    fn an_old_option_last_without_a_value_is_dropped_alone() {
        assert_eq!(
            split_of(&["x", "--sessions"]),
            (vec!["x".into()], vec!["--sessions".into()])
        );
    }

    #[test]
    fn other_arguments_are_kept_as_given() {
        let args = ["--session", "abc", "--sessionsX", "$(rm -rf ~); echo"];
        assert_eq!(split_of(&args), (args.map(String::from).to_vec(), vec![]));
    }
}
