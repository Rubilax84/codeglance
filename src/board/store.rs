//! Where a repository's board lives: `<boards>/<key>/`, the key a hash of
//! the repository's path, so two repositories never share one and nothing
//! of it sits inside a repository. `board.jsonl` holds the entries, one a
//! line, appended; `present/<pid>` marks a process at the board while it
//! runs (`marks`); `root` names the repository for whoever looks at the folders;
//! `board.lock` gives its writers their turns (`writers_turn`).
//! Everything 0600 in folders 0700: agents write what they decided there.

use super::entry::{Entry, Kind};
use super::lapse::lapsed;
use super::marks::Marks;
use super::presence::{Mark, MarkGuard, parent};
use crate::hash::path_key;
use crate::home::home;
use crate::sessions::session_dir::{PRIVATE_FILE_MODE, create_private_dir};
use crate::turn::Turn;
use anyhow::{Context, Result};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// Where every repository's board is kept, under the home directory.
pub const BOARDS_DIR: &str = ".cache/codeglance/board";
const LOCK_FILE: &str = "board.lock";
/// How long a writer waits for its turn. A turn is one line appended, or
/// a quarter megabyte rewritten: far less than this.
const TURN_WAIT: Duration = Duration::from_secs(2);
const ENTRIES_FILE: &str = "board.jsonl";
const ROOT_FILE: &str = "root";
/// Past this size the board drops what is older than `KEPT`.
const PRUNE_BYTES: u64 = 256 * 1024;
/// How long an entry is kept once the board has grown.
pub const KEPT: Duration = Duration::from_secs(14 * 24 * 60 * 60);

#[derive(Clone)]
pub struct Board {
    dir: PathBuf,
    /// Past this size an append prunes: `PRUNE_BYTES`, lower in tests.
    prune_bytes: u64,
}

impl Board {
    /// The board of the repository at `root`, among the boards in `boards`.
    pub fn new(boards: &Path, root: &Path) -> Board {
        Board {
            dir: boards.join(path_key(root)),
            prune_bytes: PRUNE_BYTES,
        }
    }

    /// `$HOME/.cache/codeglance/board`, or `None` without a home directory.
    pub fn boards_dir() -> Option<PathBuf> {
        home().map(|home| home.join(BOARDS_DIR))
    }

    /// The board of the repository at `root` among the boards this one is
    /// among: another repository's, for a seat that works in several.
    pub fn sibling(&self, root: &Path) -> Board {
        let boards = self.dir.parent().unwrap_or(&self.dir);
        Board {
            dir: boards.join(path_key(root)),
            prune_bytes: self.prune_bytes,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    #[cfg(test)]
    fn pruned_past(self, prune_bytes: u64) -> Board {
        Board {
            prune_bytes,
            ..self
        }
    }

    /// Adds `entry`; the board is made on its first entry. The line is
    /// written in the writer's turn (`writers_turn`), so no prune drops it; when
    /// the turn does not come within `TURN_WAIT` it is written all the
    /// same and the prune is skipped: a board a little larger is better
    /// than a claim nobody sees.
    pub fn append(&self, entry: &Entry, root: &Path) -> Result<()> {
        self.make(root)?;
        let file = self.dir.join(ENTRIES_FILE);
        let line = format!("{}\n", serde_json::to_string(entry)?);
        let turn = writers_turn(&self.dir);
        private_file(&file, true)?
            .write_all(line.as_bytes())
            .context("the board could not be written")?;
        if turn.is_some() && fs::metadata(&file).is_ok_and(|meta| meta.len() > self.prune_bytes) {
            self.prune(entry.at);
        }
        Ok(())
    }

    /// Every entry, in the order written; a line that is not one is left out.
    /// A claim whose holder has been silent too long is cut short
    /// (`lapse`), so every reader that asks which claims hold agrees on it.
    pub fn entries(&self) -> Vec<Entry> {
        self.read_entries().unwrap_or_default()
    }

    /// `entries`, telling a board that is not there (none) from one that
    /// could not be read: a gate that fails open says which it was.
    pub fn read_entries(&self) -> std::io::Result<Vec<Entry>> {
        Ok(lapsed(self.written()?, &self.marks()))
    }

    /// The entries as they were written, claims at their full time.
    fn written(&self) -> std::io::Result<Vec<Entry>> {
        let text = match fs::read_to_string(self.dir.join(ENTRIES_FILE)) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        Ok(text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect())
    }

    /// The board's size and when it was last written: a reader that kept
    /// the same stamp has nothing new to read. The size changes with every
    /// entry even where the file system keeps the time to the second.
    pub fn stamp(&self) -> Option<String> {
        let meta = fs::metadata(self.dir.join(ENTRIES_FILE)).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(format!("{}-{}", meta.len(), modified.as_nanos()))
    }

    /// Marks the process `pid` at the board as `by` until the guard goes;
    /// the server touches the mark at its calls, which the mark says.
    pub fn enter(&self, by: &str, pid: u32, since: u64, root: &Path) -> Result<MarkGuard> {
        self.make(root)?;
        self.marks().write(&Mark {
            by: by.to_owned(),
            pid,
            since,
            parent: parent(),
            session: None,
            touched: true,
        })
    }

    /// Who is at the board.
    pub fn marks(&self) -> Marks {
        Marks::of(&self.dir)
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
    /// entry, and whatever older still holds a claim (`held`). Run only in
    /// the writer's turn: no other line is appended while it rewrites.
    fn prune(&self, now: u64) {
        let cutoff = now.saturating_sub(KEPT.as_micros() as u64);
        let entries: Vec<(Entry, String)> = self
            .written()
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| entry.at >= cutoff)
            .filter_map(|entry| {
                let line = serde_json::to_string(&entry).ok()? + "\n";
                Some((entry, line))
            })
            .collect();
        let mut size = 0;
        let newest = entries
            .iter()
            .rev()
            .take_while(|(_, line)| {
                size += line.len() as u64;
                size <= self.prune_bytes / 2
            })
            .count();
        let held = held(entries.iter().map(|(entry, _)| entry), now);
        let kept: String = entries
            .iter()
            .enumerate()
            .filter(|(at, _)| *at >= entries.len() - newest || held[*at])
            .map(|(_, (_, line))| line.as_str())
            .collect();
        let _ = crate::atomic::write_private(&self.dir.join(ENTRIES_FILE), kept.as_bytes());
    }
}

/// For each entry, whether pruning must keep it: a claim that has not run
/// out by `now`, and a later release by its writer, which ends it - dropped
/// alone, the claim would hold again.
fn held<'a>(entries: impl Iterator<Item = &'a Entry>, now: u64) -> Vec<bool> {
    let mut claiming: HashSet<&str> = HashSet::new();
    entries
        .map(|entry| match entry.kind {
            Kind::Claim if entry.until.is_some_and(|until| until > now) => {
                claiming.insert(&entry.by);
                true
            }
            Kind::Release => claiming.contains(entry.by.as_str()),
            _ => false,
        })
        .collect()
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

/// A writer's turn at the board in `dir`. An append and the prune that
/// rewrites the file both take it: a line appended while a prune had read
/// the file and not yet renamed its rewrite over it would go into the file
/// the rename unlinks, and a lost claim or release is two agents editing
/// one file unwarned. `None` when it did not come within `TURN_WAIT`.
pub(crate) fn writers_turn(dir: &Path) -> Option<Turn> {
    Turn::take(&dir.join(LOCK_FILE), TURN_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::marks::PRESENT_DIR;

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
        assert_eq!(path_key(&one).len(), 16);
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

    /// A claim that has not run out outlives any number of notes after it,
    /// and so does a release that ended it; a claim that ran out does not.
    #[test]
    fn a_grown_board_keeps_the_claims_still_open_and_their_releases() {
        let (_dir, board, root) = board();
        let hour = 60 * 60 * 1_000_000u64;
        let now = 1000 * hour;
        let claim = |by: &str, file: &str, until: u64| {
            Entry::claim(by, vec![file.to_owned()], "work", now - hour, until, None).unwrap()
        };
        board
            .append(&claim("a 1", "open.ts", now + hour), &root)
            .unwrap();
        board
            .append(&claim("b 2", "ran-out.ts", now - 1), &root)
            .unwrap();
        board
            .append(&claim("c 3", "ended.ts", now + hour), &root)
            .unwrap();
        let ended = Entry::release("c 3", vec!["ended.ts".to_owned()], now - hour);
        board.append(&ended, &root).unwrap();
        let stray = Entry::release("d 4", vec![], now - hour);
        board.append(&stray, &root).unwrap();
        let text = "x".repeat(400);
        for _ in 0..(PRUNE_BYTES / 400) {
            board
                .append(&Entry::note("e 5", &text, now).unwrap(), &root)
                .unwrap();
        }
        let entries = board.entries();
        let files = |kind: Kind| -> Vec<String> {
            let of = entries.iter().filter(|entry| entry.kind == kind);
            of.flat_map(|entry| entry.files.clone()).collect()
        };
        assert_eq!(files(Kind::Claim), ["open.ts", "ended.ts"]);
        assert_eq!(files(Kind::Release), ["ended.ts"], "d 4 held nothing");
        let open = crate::board::open_claims(&entries, now, |_| true);
        assert_eq!(open.len(), 1, "{open:?}");
        assert_eq!(open[0].files, ["open.ts"]);
    }

    /// The board, the repository and the writer a child process of
    /// `writers_in_processes_of_their_own_lose_no_claim` is given.
    const WRITER_BOARDS: &str = "CODEGLANCE_TEST_WRITER_BOARDS";
    const WRITER_ROOT: &str = "CODEGLANCE_TEST_WRITER_ROOT";
    const WRITER_NAME: &str = "CODEGLANCE_TEST_WRITER_NAME";
    const WRITERS: usize = 6;
    const CLAIMS_EACH: usize = 120;
    /// So low that nearly every append prunes: every line is a claim
    /// still open, which a prune keeps, so the board never shrinks below it.
    const LOW_PRUNE_BYTES: u64 = 4 * 1024;

    fn writer_claim(writer: &str, n: usize, now: u64) -> Entry {
        let hour = 60 * 60 * 1_000_000u64;
        let file = format!("{writer}-{n}.ts");
        Entry::claim(writer, vec![file], "race", now, now + hour, None).unwrap()
    }

    /// One writer of the race, in a process of its own; it does nothing
    /// when run without the race's environment.
    #[test]
    #[ignore = "a child process of writers_in_processes_of_their_own_lose_no_claim"]
    fn one_writer_of_the_race() {
        let (Ok(boards), Ok(root), Ok(writer)) = (
            std::env::var(WRITER_BOARDS),
            std::env::var(WRITER_ROOT),
            std::env::var(WRITER_NAME),
        ) else {
            return;
        };
        let root = PathBuf::from(root);
        let board = Board::new(Path::new(&boards), &root).pruned_past(LOW_PRUNE_BYTES);
        for n in 0..CLAIMS_EACH {
            board
                .append(&writer_claim(&writer, n, crate::board::now()), &root)
                .unwrap();
        }
    }

    /// Writers in processes of their own, a prune at nearly every append:
    /// a line appended while another writer's prune rewrote the file would
    /// be lost with the file the rename unlinks.
    #[test]
    fn writers_in_processes_of_their_own_lose_no_claim() {
        let (dir, board, root) = board();
        let boards = dir.path().join("boards");
        let test = "board::store::tests::one_writer_of_the_race";
        let children: Vec<_> = (0..WRITERS)
            .map(|writer| {
                std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", test, "--ignored", "--test-threads=1"])
                    .env(WRITER_BOARDS, &boards)
                    .env(WRITER_ROOT, &root)
                    .env(WRITER_NAME, format!("w{writer}"))
                    .stdout(std::process::Stdio::null())
                    .spawn()
                    .unwrap()
            })
            .collect();
        for mut child in children {
            assert!(child.wait().unwrap().success());
        }
        let claimed: HashSet<String> = board
            .entries()
            .into_iter()
            .flat_map(|entry| entry.files)
            .collect();
        let lost: Vec<String> = (0..WRITERS)
            .flat_map(|writer| (0..CLAIMS_EACH).map(move |n| format!("w{writer}-{n}.ts")))
            .filter(|file| !claimed.contains(file))
            .collect();
        assert!(
            lost.is_empty(),
            "{} lost: {:?}",
            lost.len(),
            &lost[..lost.len().min(5)]
        );
        let size = fs::metadata(board.dir().join(ENTRIES_FILE)).unwrap().len();
        assert!(size > LOW_PRUNE_BYTES, "it pruned, and kept the claims");
    }

    #[test]
    fn a_writer_kept_waiting_still_writes_and_leaves_the_prune() {
        let (_dir, board, root) = board();
        let now = crate::board::now();
        let old = Entry::note("a 1", "older than the board keeps", 1).unwrap();
        board.append(&old, &root).unwrap();
        let board = board.pruned_past(1);
        let held = writers_turn(board.dir()).unwrap();
        board.append(&writer_claim("b 2", 0, now), &root).unwrap();
        assert_eq!(board.entries().len(), 2, "written, nothing pruned");
        drop(held);
        board.append(&writer_claim("b 2", 1, now), &root).unwrap();
        let texts: Vec<Kind> = board.entries().iter().map(|entry| entry.kind).collect();
        assert_eq!(texts, [Kind::Claim, Kind::Claim], "pruned in its turn");
    }

    #[test]
    fn a_mark_shows_a_running_process_until_it_leaves_and_a_dead_one_is_removed() {
        let (_dir, board, root) = board();
        let own = std::process::id();
        let guard = board.enter("codex 1", own, 5, &root).unwrap();
        let dead = board.dir().join(PRESENT_DIR).join("999999999");
        fs::write(&dead, r#"{"by":"ghost","pid":999999999,"since":1}"#).unwrap();
        fs::write(board.dir().join(PRESENT_DIR).join("junk"), "not a mark").unwrap();
        let present = board.marks().present();
        assert_eq!(present.len(), 1);
        assert_eq!((present[0].by.as_str(), present[0].pid), ("codex 1", own));
        assert!(!dead.exists(), "the dead mark is removed");
        drop(guard);
        assert!(board.marks().present().is_empty(), "it left");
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
            assert!(board.marks().is_running_seat(&taken), "{taken}");
        }
        for free in [
            "aider".to_owned(),
            format!("claude-code {pid}0"),
            "claude-code".to_owned(),
        ] {
            assert!(!board.marks().is_running_seat(&free), "{free}");
        }
    }
}
