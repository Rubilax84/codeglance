//! The pull request a `gh pr diff` shows, measured by a stand-in `gh`.

use super::*;

const PR: &str = r#"{"additions":300,"deletions":200,"files":[
  {"path":"src/small.rs","additions":1,"deletions":1},
  {"path":"package-lock.json","additions":300,"deletions":150},
  {"path":"ui/app.min.js","additions":1,"deletions":1}]}"#;

fn gh_answers(json: &str) -> String {
    format!("cat <<'EOF'\n{json}\nEOF")
}

#[test]
fn a_pull_request_over_the_limit_is_refused_with_its_files() {
    let session = Session::new(1);
    let guard = session.guard(&gh_answers(PR));
    let event = session.event("Bash", "gh pr diff 42", session.repo.path());
    let text = guard.refusal(&event).unwrap();
    assert!(text.contains("500 changed lines"), "{text}");
    let (lock, small) = (
        text.find("package-lock.json |"),
        text.find("src/small.rs |"),
    );
    assert!(lock < small, "largest first: {text}");
    assert!(
        text.contains("skip them: package-lock.json, ui/app.min.js."),
        "{text}"
    );
    assert!(text.contains("`gh pr diff 42 --name-only`"), "{text}");
    assert!(text.contains("git fetch origin pull/42/head"), "{text}");
    assert!(text.contains("same call again"), "{text}");
}

#[test]
fn a_pull_request_of_no_more_than_the_limit_runs() {
    let session = Session::new(1);
    let event = session.event("Bash", "gh pr diff 42", session.repo.path());
    let at = format!(r#"{{"additions":{LARGE_DIFF_LINES},"deletions":0,"files":[]}}"#);
    assert_eq!(session.guard(&gh_answers(&at)).refusal(&event), None);
    let over = format!(
        r#"{{"additions":{},"deletions":0,"files":[]}}"#,
        LARGE_DIFF_LINES + 1
    );
    assert!(session.guard(&gh_answers(&over)).refusal(&event).is_some());
}

#[test]
fn a_pull_request_nobody_could_measure_runs() {
    let session = Session::new(1);
    let event = session.event("Bash", "gh pr diff 42", session.repo.path());
    let failing_after_answering = format!("{}\nexit 1", gh_answers(PR));
    for body in [
        "exit 1",
        "echo not json",
        "echo '{}'",
        failing_after_answering.as_str(),
    ] {
        assert_eq!(session.guard(body).refusal(&event), None, "{body}");
    }
    let guard = DiffGuard::new(
        session.sessions.path().to_path_buf(),
        Measurer::with_gh("/no/such/gh".into(), Duration::from_secs(1)),
    );
    assert_eq!(guard.refusal(&event), None);
}

#[test]
fn a_pull_request_diff_that_is_not_the_whole_output_runs() {
    let session = Session::new(1);
    let guard = session.guard(&gh_answers(PR));
    for command in [
        "gh pr diff 42 | head",
        "gh pr diff 42 --name-only",
        "gh pr diff 42 > out",
    ] {
        let event = session.event("Bash", command, session.repo.path());
        assert_eq!(guard.refusal(&event), None, "{command}");
    }
}

#[test]
fn a_pull_request_measured_past_the_deadline_runs_at_the_deadline() {
    let session = Session::new(1);
    let event = session.event("Bash", "gh pr diff 42", session.repo.path());
    let slow = format!("sleep 30\n{}", gh_answers(PR));
    let guard = session.guard_within(&slow, Duration::from_millis(300));
    let started = Instant::now();
    assert_eq!(guard.refusal(&event), None);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
}
