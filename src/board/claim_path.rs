//! A path a claim names, as the board keeps it: from the repository's top
//! level, spelled one way however it was typed, so two claims of one file
//! meet. `./src/../src/a.rs` is `src/a.rs`; on a disk that ignores case
//! `SRC/A.rs` is `src/a.rs` as the disk spells it, as is a link inside the
//! repository the file it leads to; a folder is named with a `/` after it
//! (`src/`), and its claim meets every file under it (`Item::covers`). A
//! path that leaves the repository, written so or through a link, is
//! refused.

use super::item::{HOME_MARK, SYMBOL_MARK, split};
use crate::shown::echoed;
use anyhow::{Result, bail};
use std::path::{Component, Path, PathBuf};

/// What follows a folder's name in a claim.
pub const FOLDER_MARK: char = '/';

/// The path `name` as the board names it: from `root`, spelled once, with
/// its `#Symbol`; refused when it leaves the repository.
pub fn path_named(root: &Path, name: &str) -> Result<String> {
    let (name, symbol) = split(name)?;
    let path = Path::new(name);
    let written = match path.is_absolute() {
        true => match inside(root, path) {
            Some(inside) => inside,
            None => bail!("{} is outside the repository", echoed(name)),
        },
        false => path.to_path_buf(),
    };
    let Some(relative) = resolved(&written) else {
        bail!("{} leaves the repository", echoed(name));
    };
    if leads_out(root, &relative) {
        bail!("{} leaves the repository", echoed(name));
    }
    let relative = as_on_disk(root, &relative);
    let file = spelled_once(&relative);
    Ok(match symbol {
        Some(symbol) if !file.is_empty() => format!("{file}{SYMBOL_MARK}{symbol}"),
        None if !file.is_empty() && root.join(&relative).is_dir() => format!("{file}{FOLDER_MARK}"),
        _ => file,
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

/// `relative` with each `..` taking away the part before it, as written:
/// `None` when one would climb above the top level, or out of a `~` part,
/// which a shell would have read as a home directory. A link is not
/// followed here; `leads_out` judges where the path really is.
fn resolved(relative: &Path) -> Option<PathBuf> {
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for part in relative.components() {
        match part {
            Component::Normal(name) => parts.push(name),
            Component::ParentDir => {
                let left = parts.pop()?;
                if left.to_string_lossy().starts_with(HOME_MARK) {
                    return None;
                }
            }
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }
    Some(parts.iter().collect())
}

/// Whether `relative` under `root` is reached through a link that leads
/// out of it: judged by where the deepest part that is there really is,
/// as a lexical check cannot. A link that leads nowhere is out too; a task's
/// name, which is no file, is the root's.
fn leads_out(root: &Path, relative: &Path) -> bool {
    let Ok(real_root) = std::fs::canonicalize(root) else {
        return false;
    };
    let (there, _) = deepest_there(root, relative);
    std::fs::canonicalize(&there).map_or(true, |real| !real.starts_with(&real_root))
}

/// `relative` as the disk spells it: the deepest part of it that is there
/// where it really is under `root` (its case as the disk keeps it, a link
/// inside the repository followed), the rest as written. As written when
/// the disk cannot tell.
fn as_on_disk(root: &Path, relative: &Path) -> PathBuf {
    let (there, rest) = deepest_there(root, relative);
    let real = std::fs::canonicalize(root).and_then(|real_root| {
        let real = std::fs::canonicalize(&there)?;
        real.strip_prefix(&real_root)
            .map(Path::to_path_buf)
            .map_err(std::io::Error::other)
    });
    match real {
        Ok(real) => real.join(rest),
        Err(_) => relative.to_path_buf(),
    }
}

/// The deepest part of `root/relative` that is there, and what of
/// `relative` is left after it.
fn deepest_there(root: &Path, relative: &Path) -> (PathBuf, PathBuf) {
    let mut there = root.join(relative);
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    while there.symlink_metadata().is_err() {
        match there.file_name() {
            Some(name) => rest.push(name.to_owned()),
            None => break,
        }
        if !there.pop() {
            break;
        }
    }
    (there, rest.iter().rev().collect())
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

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/long.ts"), "").unwrap();
        (dir, root)
    }

    #[test]
    fn a_path_that_climbs_back_in_is_named_where_it_lands() {
        let (_dir, root) = repo();
        let named = |name: &str| path_named(&root, name);
        assert_eq!(named("./src/../src/long.ts").unwrap(), "src/long.ts");
        assert_eq!(named("src/x/../long.ts").unwrap(), "src/long.ts");
        assert_eq!(
            named(&root.join("src/../src/long.ts").display().to_string()).unwrap(),
            "src/long.ts"
        );
        assert_eq!(named("src/..").unwrap(), "", "the root names nothing");
        for out in ["..", "../repo/src/long.ts", "src/../../x.ts", "./../x"] {
            assert!(named(out).is_err(), "{out}");
        }
        assert_eq!(resolved(Path::new("a/../../b")), None);
        assert_eq!(resolved(Path::new("~/../b")), None, "out of a home");
        assert_eq!(
            resolved(Path::new("~x/a/../b")),
            Some(PathBuf::from("~x/b"))
        );
        assert_eq!(resolved(Path::new("a/./b/..")), Some(PathBuf::from("a")));
    }

    #[test]
    fn a_climb_back_through_a_link_out_is_still_refused() {
        let (dir, root) = repo();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(outside.join("deep")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("out")).unwrap();
        let named = |name: &str| path_named(&root, name);
        assert!(named("out/deep/../a.ts").is_err());
        assert!(named("src/../out/a.ts").is_err());
    }

    /// A file that is there is named as the disk spells it: on a disk that
    /// ignores case (macOS's default) two spellings are one claim; on one
    /// that keeps it they are two files, and each is named as written.
    #[test]
    fn a_path_that_is_there_is_named_as_the_disk_spells_it() {
        let (_dir, root) = repo();
        let named = |name: &str| path_named(&root, name).unwrap();
        let ignores_case = root.join("SRC/LONG.ts").exists();
        match ignores_case {
            true => {
                assert_eq!(named("SRC/LONG.ts"), "src/long.ts");
                assert_eq!(named("Src/New.ts"), "src/New.ts", "its folder is there");
                assert_eq!(named("SRC/LONG.ts#Cart.total"), "src/long.ts#Cart.total");
            }
            false => assert_eq!(named("SRC/LONG.ts"), "SRC/LONG.ts"),
        }
        assert_eq!(named("src/new/deep.ts"), "src/new/deep.ts", "not there yet");
    }

    #[test]
    fn a_link_inside_the_repository_is_named_by_where_it_leads() {
        let (_dir, root) = repo();
        std::os::unix::fs::symlink("src", root.join("in")).unwrap();
        assert_eq!(path_named(&root, "in/long.ts").unwrap(), "src/long.ts");
        assert_eq!(path_named(&root, "in/new.ts").unwrap(), "src/new.ts");
    }

    #[test]
    fn a_folder_is_named_with_a_slash_after_it() {
        let (_dir, root) = repo();
        let named = |name: &str| path_named(&root, name).unwrap();
        assert_eq!(named("src"), "src/");
        assert_eq!(named("./src/"), "src/");
        assert_eq!(named(&root.join("src").display().to_string()), "src/");
        assert_eq!(named("src/long.ts"), "src/long.ts");
        assert_eq!(named("lib"), "lib", "not there: as written");
    }
}
