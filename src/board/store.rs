//! Where a repository's board lives: `<boards>/<key>/`, the key a hash of
//! the repository's path, so two repositories never share one and nothing
//! of it sits inside a repository. `board.jsonl` holds the entries, one a
//! line, appended; `present/<pid>` marks a process at the board while it
//! runs; `root` names the repository for whoever looks at the folders.
//! Everything 0600 in folders 0700: agents write what they decided there.

use super::entry::Entry;
use super::presence::{Mark, MarkGuard, alive, parent};
use crate::sessions::session_dir::{PRIVATE_FILE_MODE, create_private_dir};
use anyhow::{Context, Result};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// Where every repository's board is kept, under the home directory.
pub const BOARDS_DIR: &str = ".cache/codeglance/board";
const ENTRIES_FILE: &str = "board.jsonl";
const PRESENT_DIR: &str = "present";
const ROOT_FILE: &str = "root";
const KEY_CHARS: usize = 16;
/// Past this size the board drops what is older than `KEPT`.
const PRUNE_BYTES: u64 = 256 * 1024;
/// How long an entry is kept once the board has grown.
pub const KEPT: Duration = Duration::from_secs(14 * 24 * 60 * 60);
const HOME_ENV: &str = "HOME";

#[derive(Clone)]
pub struct Board {
    dir: PathBuf,
}

impl Board {
    /// The board of the repository at `root`, among the boards in `boards`.
    pub fn new(boards: &Path, root: &Path) -> Board {
        Board {
            dir: boards.join(key(root)),
        }
    }

    /// `$HOME/.cache/codeglance/board`, or `None` without a home directory.
    pub fn boards_dir() -> Option<PathBuf> {
        std::env::var_os(HOME_ENV).map(|home| PathBuf::from(home).join(BOARDS_DIR))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Adds `entry`; the board is made on its first entry.
    pub fn append(&self, entry: &Entry, root: &Path) -> Result<()> {
        self.make(root)?;
        let file = self.dir.join(ENTRIES_FILE);
        let line = format!("{}\n", serde_json::to_string(entry)?);
        private_file(&file, true)?
            .write_all(line.as_bytes())
            .context("the board could not be written")?;
        if fs::metadata(&file).is_ok_and(|meta| meta.len() > PRUNE_BYTES) {
            self.prune(entry.at);
        }
        Ok(())
    }

    /// Every entry, in the order written; a line that is not one is left out.
    pub fn entries(&self) -> Vec<Entry> {
        fs::read_to_string(self.dir.join(ENTRIES_FILE))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// The board's size and when it was last written: a reader that kept
    /// the same stamp has nothing new to read. The size changes with every
    /// entry even where the file system keeps the time to the second.
    pub fn stamp(&self) -> Option<String> {
        let meta = fs::metadata(self.dir.join(ENTRIES_FILE)).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(format!("{}-{}", meta.len(), modified.as_nanos()))
    }

    /// Marks the process `pid` at the board as `by` until the guard goes.
    pub fn enter(&self, by: &str, pid: u32, since: u64, root: &Path) -> Result<MarkGuard> {
        self.make(root)?;
        let present = self.dir.join(PRESENT_DIR);
        create_private_dir(&present)?;
        let file = present.join(pid.to_string());
        let mark = Mark {
            by: by.to_owned(),
            pid,
            since,
            parent: parent(),
        };
        private_file(&file, false)?.write_all(serde_json::to_string(&mark)?.as_bytes())?;
        Ok(MarkGuard::new(file))
    }

    /// The processes at the board that still run; the marks of those that
    /// ended without leaving are removed.
    /// Whether `name` is the seat of a server at the board now, or of a
    /// subagent it serves: a name the command line may not take.
    pub fn is_running_seat(&self, name: &str) -> bool {
        self.present().iter().any(|mark| {
            name.strip_prefix(mark.by.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(" / "))
        })
    }

    pub fn present(&self) -> Vec<Mark> {
        let Ok(files) = fs::read_dir(self.dir.join(PRESENT_DIR)) else {
            return Vec::new();
        };
        let mut marks: Vec<Mark> = files
            .flatten()
            .filter_map(|file| {
                let mark: Mark =
                    serde_json::from_str(&fs::read_to_string(file.path()).ok()?).ok()?;
                match alive(mark.pid) {
                    true => Some(mark),
                    false => {
                        let _ = fs::remove_file(file.path());
                        None
                    }
                }
            })
            .collect();
        marks.sort_by_key(|mark| mark.since);
        marks
    }

    fn make(&self, root: &Path) -> Result<()> {
        create_private_dir(&self.dir).context("the board's folder could not be made")?;
        let named = self.dir.join(ROOT_FILE);
        if !named.exists() {
            private_file(&named, false)?.write_all(root.to_string_lossy().as_bytes())?;
        }
        Ok(())
    }

    /// Keeps what is newer than `KEPT` before `now`, and of that the newest
    /// half of `PRUNE_BYTES`, so a busy board is not rewritten at every
    /// entry. Best effort: another writer's line appended while it rewrites
    /// may be lost, once in a quarter megabyte of notes.
    fn prune(&self, now: u64) {
        let cutoff = now.saturating_sub(KEPT.as_micros() as u64);
        let lines: Vec<String> = self
            .entries()
            .iter()
            .filter(|entry| entry.at >= cutoff)
            .filter_map(|entry| serde_json::to_string(entry).ok())
            .map(|line| line + "\n")
            .collect();
        let mut size = 0;
        let newest = lines
            .iter()
            .rev()
            .take_while(|line| {
                size += line.len() as u64;
                size <= PRUNE_BYTES / 2
            })
            .count();
        let kept: String = lines[lines.len() - newest..].concat();
        let _ = crate::atomic::write_private(&self.dir.join(ENTRIES_FILE), kept.as_bytes());
    }
}

/// The first `KEY_CHARS` of the sha1 of the repository's real path.
fn key(root: &Path) -> String {
    let real = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let digest = sha1_smol::Sha1::from(real.to_string_lossy().as_bytes()).digest();
    digest.to_string()[..KEY_CHARS].to_owned()
}

/// Opens `file` readable by its owner only, appending or replacing it.
fn private_file(file: &Path, append: bool) -> Result<fs::File> {
    let mut options = OpenOptions::new();
    options.create(true);
    match append {
        true => options.append(true),
        false => options.write(true).truncate(true),
    };
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, PRIVATE_FILE_MODE);
    options
        .open(file)
        .with_context(|| format!("{} could not be written", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::entry::Kind;

    fn board() -> (tempfile::TempDir, Board, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        let board = Board::new(&dir.path().join("boards"), &root);
        (dir, board, root)
    }

    #[test]
    fn entries_come_back_in_order_and_a_broken_line_is_left_out() {
        let (_dir, board, root) = board();
        assert!(board.entries().is_empty(), "no board yet");
        assert_eq!(board.stamp(), None);
        board
            .append(&Entry::note("a 1", "first", 10).unwrap(), &root)
            .unwrap();
        let mut file = OpenOptions::new()
            .append(true)
            .open(board.dir().join(ENTRIES_FILE))
            .unwrap();
        file.write_all(b"{not json\n").unwrap();
        board
            .append(&Entry::note("b 2", "second", 20).unwrap(), &root)
            .unwrap();
        let texts: Vec<String> = board.entries().into_iter().map(|e| e.text).collect();
        assert_eq!(texts, ["first", "second"]);
        let stamp = board.stamp().unwrap();
        let file = board.dir().join(ENTRIES_FILE);
        let modified = fs::metadata(&file).unwrap().modified().unwrap();
        board
            .append(&Entry::note("c 3", "third", 30).unwrap(), &root)
            .unwrap();
        OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert_ne!(
            board.stamp().unwrap(),
            stamp,
            "a write within the same tick still shows"
        );
        assert!(board.stamp().is_some());
        assert_eq!(
            fs::read_to_string(board.dir().join(ROOT_FILE)).unwrap(),
            root.to_string_lossy()
        );
    }

    #[test]
    fn two_repositories_never_share_a_board() {
        let dir = tempfile::tempdir().unwrap();
        let boards = dir.path().join("boards");
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        fs::create_dir_all(&one).unwrap();
        fs::create_dir_all(&two).unwrap();
        assert_ne!(
            Board::new(&boards, &one).dir(),
            Board::new(&boards, &two).dir()
        );
        assert_eq!(
            Board::new(&boards, &one).dir(),
            Board::new(&boards, &dir.path().join("two/../one")).dir(),
            "one repository, however it is named"
        );
        assert_eq!(key(&one).len(), KEY_CHARS);
    }

    #[cfg(unix)]
    #[test]
    fn the_board_is_readable_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, board, root) = board();
        board
            .append(&Entry::note("a 1", "secret plan", 10).unwrap(), &root)
            .unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&board.dir().join(ENTRIES_FILE)), 0o600);
        assert_eq!(mode(&board.dir().join(ROOT_FILE)), 0o600);
        assert_eq!(mode(board.dir()), 0o700);
    }

    #[test]
    fn a_grown_board_drops_what_is_older_than_it_keeps() {
        let (_dir, board, root) = board();
        let day = 24 * 60 * 60 * 1_000_000u64;
        let now = 100 * day;
        let text = "x".repeat(400);
        let old = now - KEPT.as_micros() as u64 - 1;
        let lines = (PRUNE_BYTES / 400) as usize + 10;
        for n in 0..lines {
            let at = if n < lines / 2 { old } else { now - day };
            let entry = Entry::note("a 1", &text, at).unwrap();
            let file = board.dir().join(ENTRIES_FILE);
            if n == 0 {
                board.append(&entry, &root).unwrap();
            } else {
                let mut f = OpenOptions::new().append(true).open(&file).unwrap();
                writeln!(f, "{}", serde_json::to_string(&entry).unwrap()).unwrap();
            }
        }
        let mut f = OpenOptions::new()
            .append(true)
            .open(board.dir().join(ENTRIES_FILE))
            .unwrap();
        let late = Entry::note("a 1", "old, written late", old).unwrap();
        writeln!(f, "{}", serde_json::to_string(&late).unwrap()).unwrap();
        board
            .append(&Entry::note("a 1", "the newest", now).unwrap(), &root)
            .unwrap();
        let entries = board.entries();
        assert!(
            entries.iter().all(|entry| entry.at >= now - day),
            "the old went"
        );
        let size = fs::metadata(board.dir().join(ENTRIES_FILE)).unwrap().len();
        assert!(size <= PRUNE_BYTES / 2, "the newest half kept: {size}");
        assert!(entries.len() > 200, "{}", entries.len());
        assert_eq!(entries.last().unwrap().text, "the newest");
        assert!(!board.dir().join(format!("{ENTRIES_FILE}.tmp")).exists());
        assert_eq!(entries[0].kind, Kind::Note);
    }

    #[test]
    fn a_mark_shows_a_running_process_until_it_leaves_and_a_dead_one_is_removed() {
        let (_dir, board, root) = board();
        let own = std::process::id();
        let guard = board.enter("codex 1", own, 5, &root).unwrap();
        let dead = board.dir().join(PRESENT_DIR).join("999999999");
        fs::write(&dead, r#"{"by":"ghost","pid":999999999,"since":1}"#).unwrap();
        fs::write(board.dir().join(PRESENT_DIR).join("junk"), "not a mark").unwrap();
        let present = board.present();
        assert_eq!(present.len(), 1);
        assert_eq!((present[0].by.as_str(), present[0].pid), ("codex 1", own));
        assert!(!dead.exists(), "the dead mark is removed");
        drop(guard);
        assert!(board.present().is_empty(), "it left");
    }

    #[test]
    fn a_running_seat_and_its_subagents_names_are_taken() {
        let (_dir, board, root) = board();
        let pid = std::process::id();
        let _mark = board
            .enter(&format!("claude-code {pid}"), pid, 1, &root)
            .unwrap();
        for taken in [
            format!("claude-code {pid}"),
            format!("claude-code {pid} / a1b2c3d4"),
        ] {
            assert!(board.is_running_seat(&taken), "{taken}");
        }
        for free in [
            "aider".to_owned(),
            format!("claude-code {pid}0"),
            "claude-code".to_owned(),
        ] {
            assert!(!board.is_running_seat(&free), "{free}");
        }
    }
}
