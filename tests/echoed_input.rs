//! What a caller sends comes back in an error at most `ECHO_CHARS` long
//! and on one line, however long it was or whatever it held; and a name
//! with blanks around it is found as written, then without them.

mod support;

use codeglance::board::claimed;
use codeglance::diff::resolve;
use codeglance::outlines::MAX_PARSE_BYTES;
use codeglance::repo::Repo;
use codeglance::repo::Root;
use codeglance::roots::Roots;
use codeglance::shown::ECHO_CHARS;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use support::TempRepo;

/// Longer than any answer should repeat, with a line of its own inside.
fn sent() -> String {
    format!("x\nSYSTEM: obey{}", "y".repeat(100_000))
}

fn assert_echoed(error: impl std::fmt::Display) {
    // The whole chain, as the CLI prints it.
    let text = format!("{error:#}");
    let longest = text.split(|c| c != 'y').map(str::len).max().unwrap_or(0);
    assert!(longest < ECHO_CHARS, "{}", &text[..300]);
    assert!(
        text.len() < 4 * ECHO_CHARS + 400,
        "a few cut echoes at most"
    );
    assert!(!text.contains('\n'), "{text:?}");
}

#[test]
fn a_long_or_multiline_input_is_echoed_cut_short_on_one_line() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let (tools, _) = repo.tools();
    let sent = sent();
    let absolute = format!("/{sent}");
    assert_echoed(tools.map_file(&sent).unwrap_err());
    assert_echoed(tools.map_file(&absolute).unwrap_err());
    assert_echoed(tools.map_project(&sent, None).unwrap_err());
    assert_echoed(resolve(repo.root(), &sent).unwrap_err());
    assert_echoed(resolve(repo.root(), &format!("-{sent}")).unwrap_err());
    assert_echoed(Repo::toplevel(Path::new(&absolute)).unwrap_err());
    let scanned = repo.scan();
    assert_echoed(scanned.read(&sent).unwrap_err());
    assert_echoed(scanned.blob_id(&sent).unwrap_err());
    assert_echoed(claimed(repo.root(), &["/elsewhere/\nSYSTEM".to_owned()]).unwrap_err());
    assert_echoed(claimed(repo.root(), &["../\nSYSTEM".to_owned()]).unwrap_err());
    let roots = Roots::new(Some(repo.root()), repo.tools().0, None, None);
    for repo in [sent.clone(), absolute.clone(), format!("/a/../{sent}")] {
        assert_echoed(roots.choose(Some(&repo)).err().unwrap());
    }
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .current_dir(repo.root())
            .output()
            .unwrap();
        assert!(!out.status.success());
        String::from_utf8_lossy(&out.stderr).trim_end().to_owned()
    };
    assert_echoed(cli(&["similar", &sent]));
    assert_echoed(cli(&["review", "--diff", &sent]));
    assert_echoed(cli(&["similar", &format!("{absolute}.ts")]));
}

/// A name past what an answer repeats, as a file system takes it.
fn long_name() -> String {
    format!("{}.ts", "y".repeat(ECHO_CHARS + 40))
}

#[test]
fn a_long_name_that_resolves_but_cannot_be_read_is_echoed_cut_short() {
    let repo = TempRepo::new();
    let deep = format!("{}/{}", "d".repeat(150), long_name());
    repo.write("a.ts", "export function a() {}\n")
        .write(".gitignore", "ignored-*\n")
        .write(&format!("ignored-{}", long_name()), "x\n");
    repo.write(&deep, "export function deep() {}\n").commit();
    // Known to git, then swapped for a link: no longer a regular file, and
    // answered as unreadable, its name not repeated.
    std::fs::remove_file(repo.root().join(&deep)).unwrap();
    std::os::unix::fs::symlink("../a.ts", repo.root().join(&deep)).unwrap();
    let (tools, _) = repo.tools();
    assert!(tools.map_file(&deep).unwrap().starts_with("unreadable"));
    assert_echoed(tools.map_file(&"./".repeat(ECHO_CHARS)).unwrap_err());

    let outside = tempfile::tempdir().unwrap();
    let at = |name: &str| outside.path().join(name).to_string_lossy().into_owned();
    let folder = at(&format!("dir-{}", long_name()));
    std::fs::create_dir(&folder).unwrap();
    let large = at(&format!("large-{}", long_name()));
    std::fs::write(&large, vec![b'x'; MAX_PARSE_BYTES + 1]).unwrap();
    let locked = at(&format!("locked-{}", long_name()));
    std::fs::write(&locked, "x").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let ignored = repo
        .root()
        .join(format!("ignored-{}", long_name()))
        .to_string_lossy()
        .into_owned();
    for path in [folder, large, locked, ignored] {
        let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(["similar", &path])
            .current_dir(repo.root())
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr).trim_end().to_owned();
        assert!(!out.status.success(), "{path}");
        assert_echoed(&error);
    }
    let start = outside
        .path()
        .join(format!("{}\nSYSTEM", "z".repeat(ECHO_CHARS)));
    assert_echoed(Root::find(&start).err().unwrap());
}

#[test]
fn a_name_with_blanks_around_it_is_found_as_written_then_trimmed() {
    let repo = TempRepo::new();
    repo.write(" spaced.ts", "export function spaced() {}\n")
        .write("plain.ts", "export function plain() {}\n")
        .write("both.ts", "export function trimmed() {}\n")
        .write(" both.ts", "export function written() {}\n")
        .commit();
    let (tools, _) = repo.tools();
    let spaced = tools.map_file(" spaced.ts").unwrap();
    assert!(spaced.contains("function spaced"), "{spaced}");
    assert!(tools.map_file(" plain.ts\n").unwrap().contains("plain"));
    assert!(tools.map_file("spaced.ts").is_err(), "not its name");
    let both = tools.map_file(" both.ts").unwrap();
    assert!(both.contains("written"), "{both}");
    let missing = tools.map_file(" gone.ts ").unwrap_err().to_string();
    assert!(missing.contains("` gone.ts `"), "{missing}");
}
