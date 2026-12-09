//! One line of the board: a note, a claim or a release, by whom and when.
//! What an agent typed is cut to one short line, and what it claims is
//! named relative to the repository, never a path outside it.

use super::item::{SYMBOL_MARK, is_task, split};
use super::session::{plain_or_none, session_id};
use super::view::shown;
use crate::neighbours::short;
use crate::shown::echoed;
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// The longest note or reason kept: enough for a decision and its why,
/// little enough for every other agent to read.
pub const NOTE_CHARS: usize = 500;
/// The most files or tasks one claim names.
pub const CLAIMED_MAX: usize = 20;
/// The longest name of one claimed file or task.
const CLAIMED_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Note,
    Claim,
    Release,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Microseconds since 1970: the order of the board, and how a reader
    /// knows what it has seen.
    pub at: u64,
    /// Who wrote it: the agent's tool and its process, or a name given.
    pub by: String,
    pub kind: Kind,
    /// The note, or why the files are claimed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// What a claim or a release is about: files relative to the
    /// repository, or a task's name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// When a claim ends by itself, in microseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
    /// The process that holds a claim: the claim ends with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// The writer's session as its client names it, when its hook told.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "plain_or_none"
    )]
    pub session: Option<String>,
}

impl Entry {
    pub fn note(by: &str, text: &str, at: u64) -> Result<Entry> {
        let text = one_line(text);
        if text.is_empty() {
            bail!("say what the note is");
        }
        Ok(Entry {
            text,
            ..Entry::bare(by, Kind::Note, at)
        })
    }

    /// A claim of `files` until `until`; `pid` ends it sooner.
    pub fn claim(
        by: &str,
        files: Vec<String>,
        why: &str,
        at: u64,
        until: u64,
        pid: Option<u32>,
    ) -> Result<Entry> {
        if files.is_empty() {
            bail!("name the files or the task to claim");
        }
        Ok(Entry {
            text: one_line(why),
            files,
            until: Some(until),
            pid,
            ..Entry::bare(by, Kind::Claim, at)
        })
    }

    /// Ends the writer's claims of `files`, of all of them when empty.
    pub fn release(by: &str, files: Vec<String>, at: u64) -> Entry {
        Entry {
            files,
            ..Entry::bare(by, Kind::Release, at)
        }
    }

    /// The entry as written in the session `session`; an id that is not
    /// plain is dropped.
    pub fn with_session(self, session: Option<&str>) -> Entry {
        Entry {
            session: session.and_then(session_id),
            ..self
        }
    }

    fn bare(by: &str, kind: Kind, at: u64) -> Entry {
        Entry {
            at,
            by: by.to_owned(),
            kind,
            text: String::new(),
            files: Vec::new(),
            until: None,
            pid: None,
            session: None,
        }
    }
}

/// `text` on one line, its spaces collapsed, cut at `NOTE_CHARS`, and
/// with each control character replaced as the board shows one: kept as
/// written, it would reach whoever reads the board's file in a terminal.
fn one_line(text: &str) -> String {
    shown(&short(text, NOTE_CHARS))
}

/// The files or tasks as the board names them: a path under `root`
/// relative to it, with its `#Symbol` when it names one, a task's name
/// (`is_task`) as given; refused when a path leaves the repository, a name
/// is too long, a symbol is not one a claim may name, or there are too many.
pub fn claimed(root: &Path, given: &[String]) -> Result<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for raw in given {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        if name.chars().count() > CLAIMED_CHARS {
            bail!("a claimed name is at most {CLAIMED_CHARS} characters");
        }
        let name = match is_task(root, name) {
            true => name.to_owned(),
            false => path_named(root, name)?,
        };
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    if names.len() > CLAIMED_MAX {
        bail!("one claim names at most {CLAIMED_MAX} files or tasks");
    }
    Ok(names)
}

/// The path `name` as the board names it: from `root`, spelled once, with
/// its `#Symbol`; refused when it leaves the repository.
fn path_named(root: &Path, name: &str) -> Result<String> {
    let (name, symbol) = split(name)?;
    let path = Path::new(name);
    let relative = match path.is_absolute() {
        true => match inside(root, path) {
            Some(inside) => inside,
            None => bail!("{} is outside the repository", echoed(name)),
        },
        false => path.to_path_buf(),
    };
    if relative
        .components()
        .any(|part| part == Component::ParentDir)
        || leads_out(root, &relative)
    {
        bail!("{} leaves the repository", echoed(name));
    }
    Ok(match (spelled_once(&relative), symbol) {
        (file, Some(symbol)) if !file.is_empty() => format!("{file}{SYMBOL_MARK}{symbol}"),
        (file, _) => file,
    })
}

/// `path` from `root`, also when one of them is reached through a link
/// (`/tmp` is `/private/tmp` on macOS); a file not made yet is placed by
/// its folder.
fn inside(root: &Path, path: &Path) -> Option<PathBuf> {
    if let Ok(inside) = path.strip_prefix(root) {
        return Some(inside.to_path_buf());
    }
    let real = std::fs::canonicalize(path).ok().or_else(|| {
        let folder = std::fs::canonicalize(path.parent()?).ok()?;
        Some(folder.join(path.file_name()?))
    })?;
    let root = std::fs::canonicalize(root).ok()?;
    real.strip_prefix(root).ok().map(Path::to_path_buf)
}

/// Whether `relative` under `root` is reached through a link that leads
/// out of it: judged by where the deepest part that is there really is,
/// as a lexical check cannot. A link that leads nowhere is out too; a task's
/// name, which is no file, is the root's.
fn leads_out(root: &Path, relative: &Path) -> bool {
    let Ok(real_root) = std::fs::canonicalize(root) else {
        return false;
    };
    let mut there = root.join(relative);
    while there.symlink_metadata().is_err() {
        if !there.pop() {
            return false;
        }
    }
    std::fs::canonicalize(&there).map_or(true, |real| !real.starts_with(&real_root))
}

/// One spelling of a path: `./src/a.rs`, `src/./a.rs` and `src/a.rs/` are
/// all `src/a.rs`, so two claims of it meet.
fn spelled_once(path: &Path) -> String {
    let parts: Vec<String> = path
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_one_short_line_and_never_empty() {
        let note = Entry::note("codex 7", "  keep\n the   lock  ", 5).unwrap();
        assert_eq!(
            (note.text.as_str(), note.kind, note.at),
            ("keep the lock", Kind::Note, 5)
        );
        assert!(Entry::note("codex 7", " \n ", 5).is_err());
        let long = Entry::note("codex 7", &"é".repeat(NOTE_CHARS + 3), 5).unwrap();
        assert_eq!(long.text.chars().count(), NOTE_CHARS + 1);
        assert!(long.text.ends_with('…'));
        let exact = Entry::note("codex 7", &"a".repeat(NOTE_CHARS), 5).unwrap();
        assert_eq!(exact.text.len(), NOTE_CHARS, "not cut at the limit");
    }

    #[test]
    fn a_note_or_a_claim_keeps_no_control_character() {
        let note = Entry::note("codex 7", "ok\u{1b}[31mred\u{7}\nnext", 5).unwrap();
        assert_eq!(note.text, "ok\u{FFFD}[31mred\u{FFFD} next");
        let claim = Entry::claim("a 1", vec!["x.rs".into()], "w\u{1b}]52;", 1, 9, None).unwrap();
        assert_eq!(claim.text, "w\u{FFFD}]52;");
    }

    #[test]
    fn a_claim_names_something_and_a_release_may_name_nothing() {
        let claim = Entry::claim("a 1", vec!["x.rs".into()], " why ", 1, 9, Some(4)).unwrap();
        assert_eq!(claim.until, Some(9));
        assert_eq!(claim.pid, Some(4));
        assert_eq!(claim.text, "why");
        assert!(Entry::claim("a 1", vec![], "why", 1, 9, None).is_err());
        let release = Entry::release("a 1", vec![], 3);
        assert_eq!((release.kind, release.files.len()), (Kind::Release, 0));
    }

    const SESSION: &str = "0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f";

    #[test]
    fn an_entry_carries_its_session_only_when_one_was_told_and_it_is_plain() {
        let claim = Entry::claim("a 1", vec!["x.rs".into()], "", 1, 9, None).unwrap();
        assert_eq!(claim.clone().with_session(None).session, None);
        let told = claim.clone().with_session(Some(SESSION));
        assert_eq!(told.session.as_deref(), Some(SESSION));
        assert_eq!(
            Entry {
                session: None,
                ..told
            },
            claim,
            "nothing else changes"
        );
        let long = "x".repeat(65);
        for odd in ["a b", "a/b", "..", long.as_str()] {
            assert_eq!(claim.clone().with_session(Some(odd)).session, None, "{odd}");
        }
    }

    #[test]
    fn a_board_line_with_or_without_a_session_reads_and_an_odd_one_reads_as_none() {
        let old = r#"{"at":5,"by":"codex 7","kind":"claim","files":["a.rs"],"until":9}"#;
        let old: Entry = serde_json::from_str(old).unwrap();
        assert_eq!((old.session, old.until), (None, Some(9)));
        let note = Entry::note("codex 7", "hi", 5)
            .unwrap()
            .with_session(Some(SESSION));
        let line = serde_json::to_string(&note).unwrap();
        assert!(
            line.contains(&format!(r#""session":"{SESSION}""#)),
            "{line}"
        );
        assert_eq!(serde_json::from_str::<Entry>(&line).unwrap(), note);
        let bare = serde_json::to_string(&Entry::note("codex 7", "hi", 5).unwrap()).unwrap();
        assert!(!bare.contains("session"), "{bare}");
        for odd in [r#""a/b""#, r#""..""#, r#""a b""#, "null", "17"] {
            let line = format!(r#"{{"at":5,"by":"c","kind":"note","text":"t","session":{odd}}}"#);
            match serde_json::from_str::<Entry>(&line) {
                Ok(entry) => assert_eq!(entry.session, None, "{odd}"),
                Err(_) => assert_eq!(odd, "17", "only a wrong type is no entry"),
            }
        }
    }

    /// The fields an older codeglance knows: it must read a line this one
    /// writes, so a session is only ever added.
    #[test]
    fn an_older_codeglance_reads_a_line_with_a_session() {
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct Older {
            at: u64,
            by: String,
            kind: Kind,
            #[serde(default)]
            text: String,
            #[serde(default)]
            files: Vec<String>,
            #[serde(default)]
            until: Option<u64>,
            #[serde(default)]
            pid: Option<u32>,
        }
        let claim = Entry::claim("a 1", vec!["x.rs".into()], "why", 1, 9, Some(4))
            .unwrap()
            .with_session(Some(SESSION));
        let older: Older = serde_json::from_str(&serde_json::to_string(&claim).unwrap()).unwrap();
        assert_eq!(
            (older.at, older.pid, older.files),
            (1, Some(4), vec!["x.rs".to_owned()])
        );
    }

    #[test]
    fn claimed_names_stay_inside_the_repository() {
        let root = Path::new("/repo");
        let names = |given: &[&str]| {
            claimed(
                root,
                &given.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            names(&["/repo/src/a.rs", "src/b.rs", " ", "src/b.rs", "task #12"]).unwrap(),
            ["src/a.rs", "src/b.rs", "task #12"]
        );
        assert!(names(&["/etc/passwd"]).is_err());
        assert!(names(&["../other/a.rs"]).is_err());
        assert!(names(&["src/../../a.rs"]).is_err());
        assert!(names(&[&"x".repeat(CLAIMED_CHARS + 1)]).is_err());
        assert!(names(&[&"x".repeat(CLAIMED_CHARS)]).is_ok());
        let many: Vec<String> = (0..=CLAIMED_MAX).map(|n| format!("f{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(names(&many).is_err());
        assert_eq!(names(&many[..CLAIMED_MAX]).unwrap().len(), CLAIMED_MAX);
        assert_eq!(
            names(&["/repo"]).unwrap(),
            Vec::<String>::new(),
            "the root itself names nothing"
        );
        assert_eq!(
            names(&[
                "./src/a.rs",
                "src/./a.rs",
                "src/a.rs/",
                "src//a.rs",
                "/repo/./src/a.rs"
            ])
            .unwrap(),
            ["src/a.rs"],
            "one file, however it is spelled"
        );
    }

    /// A path reached through a link that leads out of the folder, or
    /// nowhere, is refused, written from the root or whole; a link that
    /// stays inside, a file not made yet and a task's name are claimed.
    #[test]
    fn a_claim_through_a_link_out_of_the_repository_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("out")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("none"), root.join("gone")).unwrap();
        std::os::unix::fs::symlink("src", root.join("in")).unwrap();
        let names = |given: &str| claimed(&root, &[given.to_owned()]);
        assert!(names("out/a.rs").is_err());
        assert!(names("out").is_err());
        assert!(names(&root.join("out/a.rs").display().to_string()).is_err());
        assert!(names("gone/a.rs").is_err(), "a link that leads nowhere");
        assert_eq!(names("in/a.rs").unwrap(), ["in/a.rs"]);
        assert_eq!(names("src/new.rs").unwrap(), ["src/new.rs"]);
        assert_eq!(names("deploy docs").unwrap(), ["deploy docs"]);
    }

    /// A task's name may mention a path, `..` and all, and is kept as
    /// given; a path with a blank in it is still a path, and checked.
    #[test]
    fn a_task_naming_a_path_is_claimed_and_a_path_with_a_blank_is_still_checked() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("My Docs")).unwrap();
        let names = |given: &str| claimed(&root, &[given.to_owned()]);
        for task in [
            "fix #12 in ../../victim",
            "review ./a.rs and /etc",
            "move x/../y",
        ] {
            assert_eq!(names(task).unwrap(), [task], "{task}");
        }
        for path in [
            "../My File.md",
            "./../x y.rs",
            "/etc/pass wd",
            "My Docs/../../x.rs",
            "~/../a b.rs",
        ] {
            assert!(names(path).is_err(), "{path}");
        }
        assert_eq!(names("My Docs/./a b.md").unwrap(), ["My Docs/a b.md"]);
        assert!(names("../../victim").is_err(), "no blank, a path");
        assert!(names("a/../../x").is_err(), "no blank, a path");
        assert_eq!(
            names("~/a b.rs").unwrap(),
            ["~/a b.rs"],
            "a path, as before"
        );
    }

    #[test]
    fn a_claimed_symbol_keeps_its_file_spelled_once_and_a_bad_one_is_refused() {
        let root = Path::new("/repo");
        let names = |given: &[&str]| {
            claimed(
                root,
                &given.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            names(&[
                "/repo/src/cart.ts#Cart.total",
                "./src/cart.ts#Cart.total",
                "src/lib.rs#Parser::parse",
                "src/cart.ts",
            ])
            .unwrap(),
            [
                "src/cart.ts#Cart.total",
                "src/lib.rs#Parser::parse",
                "src/cart.ts"
            ]
        );
        assert!(names(&["src/cart.ts#Cart total"]).is_err());
        assert!(names(&["src/cart.ts#"]).is_err());
        assert!(
            names(&["/etc/passwd#root"]).is_err(),
            "the path is checked as ever"
        );
        assert!(names(&["../a.ts#Cart"]).is_err());
        assert!(
            names(&["/repo#Cart"]).is_err(),
            "no file before the `#`: a path beside the repository"
        );
        assert_eq!(names(&["fix #12 now"]).unwrap(), ["fix #12 now"]);
    }

    #[test]
    fn a_path_through_a_link_to_the_repository_is_inside_it() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir_all(real.join("src")).unwrap();
        std::fs::write(real.join("src/a.rs"), "").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let root = std::fs::canonicalize(&real).unwrap();
        for given in [link.join("src/a.rs"), link.join("src/new.rs")] {
            let given = given.to_string_lossy().into_owned();
            let name = claimed(&root, std::slice::from_ref(&given)).unwrap();
            assert_eq!(name.len(), 1, "{given}");
            assert!(name[0].starts_with("src/"), "{name:?}");
        }
        let outside = dir
            .path()
            .join("elsewhere.rs")
            .to_string_lossy()
            .into_owned();
        assert!(claimed(&root, &[outside]).is_err());
    }
}
