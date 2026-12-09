//! A diff is listed only for a repository within the reach of the event's
//! `cwd`: the refusal comes before the user is asked anything.

use super::*;

/// A repository of its own, apart from the session's.
fn other_repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    dir
}

fn refused_at(session: &Session, command: &str, cwd: &Path) -> Option<String> {
    session
        .guard("exit 1")
        .refusal(&session.event("Bash", command, cwd))
}

#[test]
fn a_diff_of_another_repository_runs() {
    let session = Session::new(500);
    let here = other_repository();
    let there = session.repo.path().display();
    for command in [
        format!("cd {there} && git show HEAD"),
        format!("cd {there} && git diff HEAD~1"),
    ] {
        assert_eq!(
            refused_at(&session, &command, here.path()),
            None,
            "{command}"
        );
    }
}

#[test]
fn a_diff_of_the_session_s_own_repository_is_refused() {
    let session = Session::new(500);
    assert!(refused_at(&session, "git show HEAD", session.repo.path()).is_some());
}

#[test]
fn a_diff_of_a_repository_in_the_folder_the_session_is_is_refused() {
    let session = Session::new(500);
    let command = format!("cd {} && git show HEAD", session.repo.path().display());
    let text = refused_at(&session, &command, session.folder.path()).unwrap();
    assert!(text.contains("a.txt"), "{text}");
}

#[test]
fn a_link_inside_the_repository_that_leads_out_runs() {
    let session = Session::new(500);
    let here = other_repository();
    std::os::unix::fs::symlink(session.repo.path(), here.path().join("link")).unwrap();
    assert_eq!(
        refused_at(&session, "cd link && git show HEAD", here.path()),
        None
    );
}

#[test]
fn without_an_absolute_cwd_nothing_is_listed() {
    let session = Session::new(500);
    let guard = session.guard("exit 1");
    let mut event = session.event("Bash", "git show HEAD", session.repo.path());
    event["cwd"] = json!("relative/dir");
    assert_eq!(guard.refusal(&event), None);
    event.as_object_mut().unwrap().remove("cwd");
    assert_eq!(guard.refusal(&event), None);
}

/// GitHub's list of a pull request's files is of a repository only when
/// that repository is the one the session stands in.
#[test]
fn a_pull_request_of_a_named_or_of_no_repository_runs() {
    let session = Session::new(1);
    let answer = r#"{"additions":300,"deletions":200,"files":[
      {"path":"src/small.rs","additions":300,"deletions":200}]}"#;
    let guard = session.guard(&format!("cat <<'EOF'\n{answer}\nEOF"));
    let at = |command: &str, cwd: &Path| guard.refusal(&session.event("Bash", command, cwd));
    assert!(at("gh pr diff 42", session.repo.path()).is_some());
    assert_eq!(
        at("gh pr diff 42 -R someone/else", session.repo.path()),
        None
    );
    assert_eq!(
        at("gh pr diff 42 --repo=someone/else", session.repo.path()),
        None
    );
    let outside = tempfile::tempdir().unwrap();
    assert_eq!(at("gh pr diff 42", outside.path()), None);
}
