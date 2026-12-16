//! The Codex session a command runs in, as Codex tells the commands it
//! runs in their environment: `CODEX_THREAD_ID`, the id its rollout's file
//! name ends in (`CODEX_SESSION_ID` repeats it). The command line takes it
//! for the board entries it writes, as the server takes a Codex call's
//! `sessionId`; a Codex call through the server needs nothing from here.

use std::ffi::OsString;

/// The id of the Codex session that runs the command.
pub const THREAD_ENV: &str = "CODEX_THREAD_ID";
/// What Claude Code sets for every command it runs. A Claude Code started
/// from a Codex command inherits `THREAD_ENV`, and a Codex started from a
/// Claude Code command inherits this: with both set the writer may be
/// either, and an entry with no session beats one with another's.
const CLAUDE_CODE_ENV: &str = "CLAUDECODE";

/// The id of the Codex session running this command, read through `var`
/// (the environment), when Codex is the one running it; the caller checks
/// that it is plain.
pub fn running_session(var: impl Fn(&str) -> Option<OsString>) -> Option<String> {
    if var(CLAUDE_CODE_ENV).is_some() {
        return None;
    }
    var(THREAD_ENV)?.into_string().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREAD: &str = "01a280fc-a39e-72e1-9253-51bb094e2c6b";

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn a_command_codex_runs_is_in_codex_s_session() {
        let vars = [(THREAD_ENV, THREAD), ("CODEX_SESSION_ID", THREAD)];
        assert_eq!(running_session(env(&vars)).as_deref(), Some(THREAD));
    }

    #[test]
    fn a_command_no_codex_runs_is_in_none() {
        assert_eq!(running_session(env(&[])), None);
        let claude = [(CLAUDE_CODE_ENV, "1")];
        assert_eq!(running_session(env(&claude)), None, "Claude Code alone");
        let session_only = [("CODEX_SESSION_ID", THREAD)];
        assert_eq!(running_session(env(&session_only)), None);
    }

    #[test]
    fn under_both_codex_and_claude_code_it_is_in_none() {
        let both = [(THREAD_ENV, THREAD), (CLAUDE_CODE_ENV, "1")];
        assert_eq!(running_session(env(&both)), None);
        let empty = [(THREAD_ENV, THREAD), (CLAUDE_CODE_ENV, "")];
        assert_eq!(running_session(env(&empty)), None, "set, if empty");
    }

    #[cfg(unix)]
    #[test]
    fn an_id_that_is_not_text_is_none() {
        use std::os::unix::ffi::OsStringExt;
        let odd = |name: &str| (name == THREAD_ENV).then(|| OsString::from_vec(vec![0xff, b'a']));
        assert_eq!(running_session(odd), None);
    }
}
