//! Git started neutral runs no program a repository's configuration names,
//! whatever the name of the filter driver, and is not started when that
//! configuration cannot be listed.

use super::*;
use crate::regular_file::tests::{fifo, within_bound};
use std::io::Write;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap()
        .status;
    assert!(status.success(), "git {args:?}");
}

/// No transport is allowed, and the repository's own
/// `protocol.file.allow` does not allow one again: whatever would make
/// git fetch, the program a remote names never runs.
#[test]
fn no_remote_is_reached_whatever_the_repository_allows() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    let mark = root.join("served");
    let serve = format!("touch '{}'; false", mark.display());
    let url = root.display().to_string();
    git(root, &["config", "remote.origin.url", &url]);
    git(root, &["config", "remote.origin.uploadpack", &serve]);
    git(root, &["config", "protocol.file.allow", "always"]);
    let mut plain = Command::new("git");
    plain.args(["-C", &url, "fetch", "-q", "origin"]);
    let _ = process::output(plain, Duration::from_secs(10));
    assert!(mark.exists(), "git itself runs it");
    std::fs::remove_file(&mark).unwrap();
    let mut neutral = command(OsStr::new("git"), root).unwrap();
    neutral.args(["fetch", "-q", "origin"]);
    let _ = process::output(neutral, Duration::from_secs(10));
    assert!(!mark.exists());
}

/// A program that only marks it ran, at `path`, leaving `mark`.
fn trap(path: &Path, mark: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Hooks are a layer of their own: even a command that does write,
/// which no reading command here is, runs none of the repository's.
#[test]
fn no_hook_the_repository_holds_ever_runs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    let mark = root.join("hooked");
    trap(&root.join(".git/hooks/pre-commit"), &mark);
    let commit = ["commit", "-q", "--allow-empty", "-m", "x"];
    git(root, &commit);
    assert!(mark.exists(), "git itself runs it");
    std::fs::remove_file(&mark).unwrap();
    let mut neutral = command(OsStr::new("git"), root).unwrap();
    neutral
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(commit);
    let _ = process::output(neutral, Duration::from_secs(10));
    assert!(!mark.exists());
}

/// Lazy fetching is refused on its own, apart from the transports: with
/// a transport allowed again, an object a partial clone lacks is still
/// not asked of its promisor remote.
#[test]
fn a_missing_object_is_not_fetched_even_where_a_transport_is_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    std::fs::write(root.join("a"), "a\n").unwrap();
    git(root, &["add", "a"]);
    git(root, &["commit", "-q", "-m", "x"]);
    let mut name = Command::new("git");
    name.arg("-C").arg(root).args(["rev-parse", "HEAD:a"]);
    let blob = process::output(name, Duration::from_secs(10)).unwrap();
    let blob = blob.trim();
    let mark = root.join("served");
    let serve = format!("touch '{}'; false", mark.display());
    let url = root.display().to_string();
    for (key, value) in [
        ("extensions.partialClone", "origin"),
        ("remote.origin.url", url.as_str()),
        ("remote.origin.promisor", "true"),
        ("remote.origin.uploadpack", serve.as_str()),
    ] {
        git(root, &["config", key, value]);
    }
    let object = root.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
    std::fs::remove_file(object).unwrap();
    let mut plain = Command::new("git");
    plain.arg("-C").arg(root).args(["cat-file", "-t", blob]);
    let _ = process::output(plain, Duration::from_secs(10));
    assert!(mark.exists(), "git itself runs it");
    std::fs::remove_file(&mark).unwrap();
    let mut neutral = command(OsStr::new("git"), root).unwrap();
    neutral
        .env("GIT_ALLOW_PROTOCOL", "file")
        .args(["cat-file", "-t", blob]);
    let _ = process::output(neutral, Duration::from_secs(10));
    assert!(!mark.exists());
}

/// Filter drivers whose names a pattern over text would miss: an empty
/// one, one that is not UTF-8 and one with a dot in it, each with a file
/// of the same size changed under it, so that git has to hash it again.
/// Each leaves `<name>-<key>` in `marks`, the byte that is not UTF-8 as `ff`.
fn hostile_filters(root: &Path, marks: &Path) {
    git(root, &["init", "-q"]);
    for (file, text) in [
        ("a.rs", "fn a() {}\n"),
        ("b.py", "b = 1\n"),
        ("c.ts", "let c;\n"),
    ] {
        std::fs::write(root.join(file), text).unwrap();
    }
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "--no-verify", "-m", "x"]);
    let mark = |name: &str| marks.join(name).display().to_string();
    let mut config = Vec::new();
    for (name, program) in [
        (&b""[..], "clean"),
        (b"n\xff", "clean"),
        (b"a.b", "process"),
    ] {
        config.extend_from_slice(b"[filter \"");
        config.extend_from_slice(name);
        config.extend_from_slice(b"\"]\n\t");
        let marked = mark(&String::from_utf8_lossy(name).replace('\u{fffd}', "ff"));
        let line = format!("{program} = \"touch '{marked}-{program}'; cat\"\n");
        config.extend_from_slice(line.as_bytes());
    }
    std::fs::OpenOptions::new()
        .append(true)
        .open(root.join(".git/config"))
        .unwrap()
        .write_all(&config)
        .unwrap();
    std::fs::write(
        root.join(".gitattributes"),
        b"*.rs filter=\n*.py filter=n\xff\n*.ts filter=a.b\n",
    )
    .unwrap();
    for (file, text) in [
        ("a.rs", "fn z() {}\n"),
        ("b.py", "z = 1\n"),
        ("c.ts", "let z;\n"),
    ] {
        std::fs::write(root.join(file), text).unwrap();
    }
}

fn marks_in(marks: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(marks)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Every git call codeglance makes, on a repository whose filters have
/// names no pattern over text lists: none of them runs, where plain git
/// runs all three.
#[test]
fn a_filter_of_any_name_runs_on_no_git_call() {
    let dir = tempfile::tempdir().unwrap();
    let (root, marks) = (dir.path().join("repo"), dir.path().join("marks"));
    std::fs::create_dir_all(&marks).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    hostile_filters(&root, &marks);
    let calls: [&[&str]; 9] = [
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
        ],
        &["ls-files", "-z", "-s", "-v"],
        &["diff", "--no-ext-diff", "--no-textconv", "HEAD", "--"],
        &["diff", "--no-ext-diff", "--no-textconv", "--"],
        &["diff", "--no-ext-diff", "--no-textconv", "--stat", "HEAD"],
        &["show", "--no-ext-diff", "--no-textconv", "HEAD"],
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        &["merge-base", "HEAD", "HEAD"],
        &["ls-files", "-z", "--others", "--exclude-standard"],
    ];
    for args in calls {
        let mut neutral = command(OsStr::new("git"), &root).unwrap();
        neutral.args(args);
        let _ = process::output(neutral, Duration::from_secs(10));
        assert_eq!(marks_in(&marks), Vec::<String>::new(), "{args:?}");
    }
    let mut plain = Command::new("git");
    plain.arg("-C").arg(&root).args(["status", "--porcelain"]);
    let _ = process::output(plain, Duration::from_secs(10));
    assert_eq!(
        marks_in(&marks),
        ["-clean", "a.b-process", "nff-clean"],
        "git itself runs them"
    );
}

/// Every key in section `filter` with a name names a driver, its name
/// taken byte for byte up to the last dot; nothing else does.
#[test]
fn every_driver_is_read_from_the_keys_whatever_its_name() {
    let keys = b"core.bare\0filter..clean\0filter.n\xff.smudge\0filter.a.b.process\0\
        filter.Up.required\0filter.clean\0filterx.y.clean\0diff.filter.x\0";
    let names: Vec<&[u8]> = vec![b"", b"Up", b"a.b", b"n\xff"];
    assert_eq!(
        drivers(keys).iter().map(Vec::as_slice).collect::<Vec<_>>(),
        names
    );
    assert_eq!(config_key(b"n\xff", "clean").len(), "filter.n?.clean".len());
}

/// A configuration that never ends to be read - an include that is a
/// FIFO - is no list of filters: git is refused, not run without them.
#[test]
fn a_configuration_that_cannot_be_listed_in_time_refuses_git() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    git(&root, &["init", "-q"]);
    let pipe = fifo(&root, "included");
    git(
        &root,
        &["config", "include.path", &pipe.display().to_string()],
    );
    let listed =
        within_bound(move || filters(OsStr::new("git"), &root, Duration::from_millis(300)));
    let error = listed.expect_err("never read to its end").to_string();
    assert!(error.contains("git is not run"), "{error}");
}

/// A configuration git cannot read, or a git that cannot be started,
/// refuses the command too.
#[test]
fn a_configuration_git_cannot_read_refuses_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    std::fs::write(root.join(".git/config"), "[core\n").unwrap();
    let error = command(OsStr::new("git"), root)
        .expect_err("a broken configuration")
        .to_string();
    assert!(error.contains("could not be listed"), "{error}");
    let missing = dir.path().join("no-git");
    let error = command(missing.as_os_str(), root)
        .expect_err("no such program")
        .to_string();
    assert_eq!(error, "running git (is it installed?)");
}

/// Whatever the caller's environment points git at, it is run on `dir`.
#[test]
fn no_inherited_variable_points_git_at_another_repository() {
    let git = bare(OsStr::new("git"), Path::new("."));
    let removed: Vec<&OsStr> = git
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name)
        .collect();
    for name in REDIRECTING {
        assert!(removed.contains(&OsStr::new(name)), "{name}");
    }
}
