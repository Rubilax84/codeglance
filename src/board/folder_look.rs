//! What a look reads in a folder of repositories. Each repository keeps a
//! board of its own and a claim of `one/src/m.rs` is written on the board
//! of `one` as `src/m.rs`, so a look at the folder's board alone misses
//! every claim inside the repositories. Here the entries of those boards
//! are read with the folder's and each file named from the folder again.
//!
//! The cost is bounded: only a repository whose board exists is read (a
//! look never makes one), and at most `MAX_BOARDS` of them. In a single
//! repository there is no other board, and the result is the board's own.

use super::across::places;
use super::entry::{Entry, Kind};
use super::store::Board;
use std::path::Path;

/// The most repository boards a look reads.
pub const MAX_BOARDS: usize = 16;

/// The entries of `board` and of the boards of the repositories of the
/// folder `root`, in the order written, the files of the repositories'
/// named from the folder.
pub fn entries(board: &Board, root: &Path) -> Vec<Entry> {
    let mut all = board.entries();
    let repos = boards_under(board, root);
    let any = !repos.is_empty();
    for (label, repo) in repos {
        all.extend(
            repo.entries()
                .into_iter()
                .map(|entry| from_folder(entry, &label)),
        );
    }
    if any {
        all.sort_by_key(|entry| entry.at);
    }
    all
}

/// `Board::stamp` of the boards `entries` reads together: it changes when
/// any of them is written.
pub fn stamp(board: &Board, root: &Path) -> Option<String> {
    let own = board.stamp();
    let stamps: Vec<String> = boards_under(board, root)
        .iter()
        .filter_map(|(_, repo)| repo.stamp())
        .collect();
    match stamps.is_empty() {
        true => own,
        false => Some(format!("{};{}", own.unwrap_or_default(), stamps.join(";"))),
    }
}

/// The repositories of the folder `root`, by name with their boards, for
/// those that have one: none for a repository on its own.
fn boards_under(board: &Board, root: &Path) -> Vec<(String, Board)> {
    places(board, root, Vec::new(), true)
        .into_iter()
        .filter_map(|place| Some((place.label?, place.board)))
        .filter(|(_, repo)| repo.dir().is_dir())
        .take(MAX_BOARDS)
        .collect()
}

/// `entry` of the board of the repository `label`, its files named from
/// the folder; a release of all there ends what is claimed in the
/// repository, not what the folder's own board holds.
fn from_folder(entry: Entry, label: &str) -> Entry {
    let files = match (entry.kind == Kind::Release, entry.files.is_empty()) {
        (true, true) => vec![format!("{label}/")],
        _ => entry
            .files
            .iter()
            .map(|file| format!("{label}/{file}"))
            .collect(),
    };
    Entry { files, ..entry }
}

#[cfg(test)]
mod tests {
    use super::super::across::tests::folder;
    use super::*;

    const MIN: u64 = 60_000_000;

    fn claim(board: &Board, root: &Path, by: &str, file: &str, at: u64) {
        let entry = Entry::claim(by, vec![file.to_owned()], "", at, at + 60 * MIN, None).unwrap();
        board.append(&entry, root).unwrap();
    }

    #[test]
    fn the_claims_in_each_repository_are_read_with_the_folders_and_named_from_it() {
        let (_dir, root, board) = folder();
        let (one, two) = (
            board.sibling(&root.join("one")),
            board.sibling(&root.join("two")),
        );
        claim(&two, &root.join("two"), "b", "src/m.rs", 3 * MIN);
        claim(&board, &root, "c", "README.md", 2 * MIN);
        claim(&one, &root.join("one"), "a", "src/m.rs", MIN);
        let seen: Vec<(String, Vec<String>)> = entries(&board, &root)
            .into_iter()
            .map(|entry| (entry.by, entry.files))
            .collect();
        assert_eq!(
            seen,
            [
                ("a".to_owned(), vec!["one/src/m.rs".to_owned()]),
                ("c".to_owned(), vec!["README.md".to_owned()]),
                ("b".to_owned(), vec!["two/src/m.rs".to_owned()]),
            ],
            "in the order written"
        );
    }

    #[test]
    fn a_repository_without_a_board_is_not_made_one_and_a_release_of_all_names_its_repository() {
        let (_dir, root, board) = folder();
        let one = board.sibling(&root.join("one"));
        board
            .append(&Entry::release("a", vec![], MIN), &root)
            .unwrap();
        one.append(&Entry::release("a", vec![], 2 * MIN), &root.join("one"))
            .unwrap();
        let all = entries(&board, &root);
        let files: Vec<_> = all.iter().map(|entry| entry.files.clone()).collect();
        assert_eq!(files, [vec![], vec!["one/".to_owned()]]);
        assert!(
            !board.sibling(&root.join("two")).dir().exists(),
            "none made"
        );
    }

    #[test]
    fn a_single_repository_reads_its_own_board_only() {
        let (_dir, root, board) = folder();
        let one = root.join("one");
        let own = board.sibling(&one);
        claim(&own, &one, "a", "src/m.rs", MIN);
        let alone = entries(&own, &one);
        assert_eq!(alone.len(), 1);
        assert_eq!(alone[0].files, ["src/m.rs"]);
        assert_eq!(stamp(&own, &one), own.stamp());
    }

    #[test]
    fn only_the_first_max_boards_are_read_and_a_write_anywhere_changes_the_stamp() {
        let (_dir, root, board) = folder();
        let one = board.sibling(&root.join("one"));
        let before = stamp(&board, &root);
        claim(&one, &root.join("one"), "a", "x", MIN);
        assert_ne!(stamp(&board, &root), before);
        for n in 0..MAX_BOARDS + 4 {
            let name = format!("r{n:02}");
            let dir = root.join(&name);
            std::fs::create_dir_all(dir.join(".git")).unwrap();
            std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
            let repo = board.sibling(&dir.canonicalize().unwrap());
            claim(&repo, &dir, "z", "f", (n as u64 + 1) * MIN);
        }
        assert_eq!(boards_under(&board, &root).len(), MAX_BOARDS);
    }
}
