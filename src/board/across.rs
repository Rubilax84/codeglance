//! A seat's claims across a folder of repositories. A session started in a
//! folder of repositories works in several of them, and each keeps a board
//! of its own, the one the agents working in that repository alone look
//! at. A claim of `one/src/a.rs` is written on the board of `one` as
//! `src/a.rs`, and a release of everything is written on each: what
//! happens at the one board of a single repository is the same, as one
//! place.

use super::entry::Entry;
use super::presence::alive;
use super::store::Board;
use super::view::{claims_of, open_claims, shown};
use crate::repo::{Repo, Root};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// One board a seat writes on, and what it writes there.
pub(super) struct Place {
    pub board: Board,
    pub root: PathBuf,
    /// The repository's name in the folder; none for the board of the
    /// seat's own root, which is the folder itself or the only repository.
    pub label: Option<String>,
    /// The files of the claim or the release that are at this board, as it
    /// names them; empty for a release of all.
    pub files: Vec<String>,
}

impl Place {
    /// `file` of this place as the seat's folder names it.
    pub fn shown(&self, file: &str) -> String {
        match &self.label {
            Some(label) => format!("{label}/{file}"),
            None => file.to_owned(),
        }
    }
}

impl Place {
    /// The lines about the others who hold any file of this place at `now`.
    pub fn others_holding(&self, name: &str, now: u64) -> Vec<String> {
        let claims = open_claims(&self.board.entries(), now, alive);
        self.files
            .iter()
            .flat_map(|file| {
                claims_of(&claims, file, Some(name))
                    .into_iter()
                    .map(|claim| {
                        format!(
                            "{} is claimed by {} too",
                            self.shown(file),
                            shown(&claim.by)
                        )
                    })
            })
            .collect()
    }

    /// The name the place goes by in an answer about several: its
    /// repository's, or the folder's own.
    pub fn label_in(&self, folder: &Path) -> String {
        self.label.clone().unwrap_or_else(|| {
            folder.file_name().map_or_else(
                || ".".to_owned(),
                |name| name.to_string_lossy().into_owned(),
            )
        })
    }

    /// `files` of this place as the seat's folder names them, joined.
    pub fn shown_all(&self, files: &[String]) -> String {
        files
            .iter()
            .map(|file| self.shown(file))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The places `files` (as the folder `root` names them) are at, the
/// folder's own first. In one repository, the one place. With `every`
/// the board of each repository of the folder is a place too, for a
/// release of all.
pub(super) fn places(board: &Board, root: &Path, files: Vec<String>, every: bool) -> Vec<Place> {
    let parts = repositories(root);
    let own = |files| Place {
        board: board.clone(),
        root: root.to_path_buf(),
        label: None,
        files,
    };
    if parts.is_empty() {
        return vec![own(files)];
    }
    let mut folder_files = Vec::new();
    let mut repos: Vec<Place> = Vec::new();
    for file in files {
        match within(&parts, &file) {
            Some((name, top, inside)) => place_of(&mut repos, board, name, top).files.push(inside),
            None => folder_files.push(file),
        }
    }
    if every {
        for (name, top) in &parts {
            place_of(&mut repos, board, name, top);
        }
    }
    let mut places = Vec::new();
    if every || !folder_files.is_empty() || repos.is_empty() {
        places.push(own(folder_files));
    }
    places.extend(repos);
    places
}

/// The repository of `parts` that holds `file`, and `file` from its top.
/// What names the repository itself (`one/`) is the folder's own.
fn within<'a>(parts: &'a [(String, PathBuf)], file: &str) -> Option<(&'a str, &'a Path, String)> {
    parts.iter().find_map(|(name, top)| {
        let inside = file.strip_prefix(name.as_str())?.strip_prefix('/')?;
        (!inside.is_empty()).then(|| (name.as_str(), top.as_path(), inside.to_owned()))
    })
}

/// The place of the repository `name` among `repos`, made when it is not
/// there yet; repositories stay in the order they were first named.
fn place_of<'a>(repos: &'a mut Vec<Place>, board: &Board, name: &str, top: &Path) -> &'a mut Place {
    let at = match repos
        .iter()
        .position(|place| place.label.as_deref() == Some(name))
    {
        Some(at) => at,
        None => {
            repos.push(Place {
                board: board.sibling(top),
                root: top.to_path_buf(),
                label: Some(name.to_owned()),
                files: Vec::new(),
            });
            repos.len() - 1
        }
    };
    &mut repos[at]
}

/// Writes each entry on the board of its place, all or none: when a write
/// fails, what was written before it is released again (best effort, the
/// release itself may fail) and the failure is returned. A claim over
/// several boards is never left on some of them only. `undo` names the
/// entry that ends what `entry` wrote at a place.
pub(super) fn append_all(writes: &[(&Place, Entry)], undo: impl Fn(&Place) -> Entry) -> Result<()> {
    for (done, (place, entry)) in writes.iter().enumerate() {
        if let Err(error) = place.board.append(entry, &place.root) {
            for (earlier, _) in &writes[..done] {
                let _ = earlier.board.append(&undo(earlier), &earlier.root);
            }
            return Err(error);
        }
    }
    Ok(())
}

/// The repositories of `root`, by name with their real top levels, when it
/// is a folder of them and no repository itself; none otherwise.
fn repositories(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(Root::Folder(folder)) = Root::find(root) else {
        return Vec::new();
    };
    folder
        .repositories()
        .into_iter()
        .filter_map(|name| {
            let top = Repo::toplevel(&root.join(&name)).ok()?;
            Some((name, top))
        })
        .collect()
}

/// What a release of the files of one place said.
#[derive(Default)]
pub(super) struct Released {
    pub lines: Vec<String>,
}

impl Released {
    /// The lines, each after `label: ` when the answer is about several
    /// boards.
    pub fn lines(&self, label: Option<&str>) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| match label {
                Some(label) => format!("{label}: {line}"),
                None => line.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
pub(in crate::board) mod tests {
    use super::*;

    /// A folder holding the repositories `one` and `two`, and its board.
    pub(in crate::board) fn folder() -> (tempfile::TempDir, PathBuf, Board) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for name in ["one", "two"] {
            std::fs::create_dir_all(root.join(name).join(".git")).unwrap();
            std::fs::write(root.join(name).join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        let board = Board::new(&root.join("boards"), &root);
        (dir, root, board)
    }

    fn names(places: &[Place]) -> Vec<(Option<&str>, Vec<&str>)> {
        places
            .iter()
            .map(|place| {
                let files = place.files.iter().map(String::as_str).collect();
                (place.label.as_deref(), files)
            })
            .collect()
    }

    #[test]
    fn files_go_to_the_board_of_their_repository_named_from_its_top() {
        let (_dir, root, board) = folder();
        let files = vec![
            "one/src/a.rs".to_owned(),
            "two/b.rs#Sym".to_owned(),
            "one/src/".to_owned(),
            "a task nobody can open".to_owned(),
        ];
        let places = places(&board, &root, files, false);
        assert_eq!(
            names(&places),
            [
                (None, vec!["a task nobody can open"]),
                (Some("one"), vec!["src/a.rs", "src/"]),
                (Some("two"), vec!["b.rs#Sym"]),
            ]
        );
        assert_eq!(places[1].shown("src/a.rs"), "one/src/a.rs");
        assert_eq!(places[0].shown("x"), "x");
        assert_eq!(
            places[1].board.dir(),
            board.sibling(&root.join("one")).dir()
        );
    }

    #[test]
    fn a_repository_itself_or_a_file_of_the_folder_stays_on_the_folders_board() {
        let (_dir, root, board) = folder();
        let files = vec![
            "one/".to_owned(),
            "README.md".to_owned(),
            "onex/a.rs".to_owned(),
        ];
        let places = places(&board, &root, files, false);
        assert_eq!(
            names(&places),
            [(None, vec!["one/", "README.md", "onex/a.rs"])]
        );
    }

    #[test]
    fn a_release_of_all_is_a_place_for_the_folder_and_every_repository() {
        let (_dir, root, board) = folder();
        let places = places(&board, &root, vec![], true);
        assert_eq!(
            names(&places),
            [(None, vec![]), (Some("one"), vec![]), (Some("two"), vec![])]
        );
    }

    #[test]
    fn nothing_to_place_is_the_one_place_of_the_folder_and_one_repository_is_one_place() {
        let (_dir, root, board) = folder();
        assert_eq!(
            names(&places(&board, &root, vec![], false)),
            [(None, vec![])]
        );
        let one = root.join("one");
        let places = places(&board, &one, vec!["src/a.rs".into()], true);
        assert_eq!(
            names(&places),
            [(None, vec!["src/a.rs"])],
            "no folder, no split"
        );
        assert_eq!(places[0].board.dir(), board.dir());
    }
}
